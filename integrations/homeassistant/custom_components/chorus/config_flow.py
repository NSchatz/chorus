"""The config flow: a host and port (primary), zeroconf discovery, reconfigure."""

from __future__ import annotations

from ipaddress import ip_address
from typing import Any

from homeassistant.config_entries import (
    SOURCE_IGNORE,
    ConfigEntry,
    ConfigFlow,
    ConfigFlowResult,
)
from homeassistant.const import CONF_HOST, CONF_PORT
from homeassistant.helpers.aiohttp_client import async_get_clientsession
import homeassistant.helpers.config_validation as cv
from homeassistant.helpers.service_info.zeroconf import ZeroconfServiceInfo
import probatio
from yarl import URL

from ._aiochorus import (
    ChorusBusyError,
    ChorusClient,
    ChorusConnectionError,
    ChorusError,
    ChorusNameError,
    ChorusUnsupportedError,
    ServerInfo,
)
from .const import CATALOG_VERSION, DEFAULT_PORT, DOMAIN

_TITLE = "chorus"


class HttpsHostError(ValueError):
    """The host was given as an ``https`` address, and the control plane is HTTP."""


def read_host(typed: str, port: int) -> tuple[str, int]:
    """Read a host as people type it: return the host alone, and the port.

    It is a name or an address, with or without a port after it, or the
    address of the server's page as a browser shows it. A port that came with
    the host counts instead of `port`. Raises `ValueError` when it is no host.
    """
    text = typed.strip()
    try:
        # Before a port is looked for: an IPv6 address is full of colons. A phone's
        # keyboard ends a line with a full stop.
        host = str(ip_address(text.removesuffix(".")))
    except ValueError:
        url = URL(text if "://" in text else f"http://{text}")
        if url.scheme == "https":
            raise HttpsHostError(text) from None
        if url.scheme != "http" or url.host is None or url.user is not None:
            raise
        host = url.host
        if url.explicit_port is not None:
            port = url.explicit_port
    # What the client will build and send, so that a host it cannot use is refused
    # here: an address with a broken zone is found out only when it is written.
    str(URL.build(scheme="http", host=host, port=port))
    return host, port


def _schema(host: str | None, port: int) -> probatio.Schema:
    return probatio.Schema(
        {
            probatio.Required(CONF_HOST, default=host)
            if host is not None
            else probatio.Required(CONF_HOST): cv.string,
            probatio.Required(CONF_PORT, default=port): probatio.Port(),
        }
    )


class ChorusConfigFlow(ConfigFlow, domain=DOMAIN):
    """Set up one chorus server."""

    VERSION = 1

    _host: str
    _port: int

    async def _async_probe(self, host: str, port: int) -> ServerInfo:
        """Ask the server who it is and read its state once."""
        client = ChorusClient(async_get_clientsession(self.hass), host, port)
        server = await client.server()
        if CATALOG_VERSION not in server.catalogs:
            raise ChorusUnsupportedError(
                f"the server implements catalog versions {server.catalogs}"
            )
        await client.state()
        return server

    async def _async_try(
        self, host: str, port: int, errors: dict[str, str]
    ) -> ServerInfo | None:
        try:
            return await self._async_probe(host, port)
        except ChorusUnsupportedError:
            errors["base"] = "unsupported_catalog"
        except ChorusConnectionError:
            errors["base"] = "cannot_connect"
        except ChorusNameError:
            errors["base"] = "name_refused"
        except ChorusError:
            errors["base"] = "invalid_response"
        return None

    async def _async_ask(
        self, user_input: dict[str, Any], errors: dict[str, str]
    ) -> tuple[ServerInfo, dict[str, Any]] | None:
        """Ask the server at the address a person typed; return it and the address."""
        try:
            host, port = read_host(user_input[CONF_HOST], user_input[CONF_PORT])
        except HttpsHostError:
            errors[CONF_HOST] = "https_host"
            return None
        except ValueError:
            errors[CONF_HOST] = "invalid_host"
            return None
        server = await self._async_try(host, port, errors)
        if server is None:
            return None
        return server, {CONF_HOST: host, CONF_PORT: port}

    async def _async_is_at(
        self, server_id: str | None, host: str, port: int
    ) -> bool | None:
        """Say whether the server with this id answers at an address.

        None when a chorus server is there and does not say which one it is: it
        is busy, or does not answer to the name it was asked by.
        """
        client = ChorusClient(async_get_clientsession(self.hass), host, port)
        try:
            return (await client.server()).id == server_id
        except ChorusBusyError, ChorusNameError:
            return None
        except ChorusError:
            return False

    async def _async_moved(
        self, entry: ConfigEntry | None, host: str, port: int
    ) -> dict[str, Any] | None:
        """Return the discovered address when an entry's server has moved to it.

        The server itself is asked, by its id: it has moved when it no longer
        answers at the address the entry has and does answer at the new one. A
        server with two addresses, or an entry set up with a name, stays as it is,
        and a busy server is still at its address.
        """
        if entry is None or entry.source == SOURCE_IGNORE:
            return None
        known = entry.data[CONF_HOST], entry.data[CONF_PORT]
        if known == (host, port):
            return None
        if await self._async_is_at(entry.unique_id, *known) is not False:
            return None
        if not await self._async_is_at(entry.unique_id, host, port):
            return None
        if (entry.data[CONF_HOST], entry.data[CONF_PORT]) != known:
            # A person gave the entry an address while the two were asked: theirs stays.
            return None
        return {CONF_HOST: host, CONF_PORT: port}

    async def async_step_user(
        self, user_input: dict[str, Any] | None = None
    ) -> ConfigFlowResult:
        """Ask for the server's host and control port."""
        errors: dict[str, str] = {}
        if user_input is not None:
            answer = await self._async_ask(user_input, errors)
            if answer is not None:
                server, address = answer
                # What a person typed does not wait for a discovery of the same server.
                await self.async_set_unique_id(server.id, raise_on_progress=False)
                self._abort_if_unique_id_configured()
                return self.async_create_entry(title=_TITLE, data=address)
        return self.async_show_form(
            step_id="user",
            data_schema=self.add_suggested_values_to_schema(
                _schema(None, DEFAULT_PORT), user_input
            ),
            errors=errors,
        )

    async def async_step_zeroconf(
        self, discovery_info: ZeroconfServiceInfo
    ) -> ConfigFlowResult:
        """Handle a `_chorus-ctl._tcp.local.` advertisement."""
        host = discovery_info.host
        port = discovery_info.port or DEFAULT_PORT
        if server_id := discovery_info.properties.get("id"):
            # A server already set up that moved: its entry follows it.
            entry = await self.async_set_unique_id(server_id)
            self._abort_if_unique_id_configured(
                updates=await self._async_moved(entry, host, port)
            )
        errors: dict[str, str] = {}
        server = await self._async_try(host, port, errors)
        if server is None:
            return self.async_abort(reason=errors["base"])
        entry = await self.async_set_unique_id(server.id)
        self._abort_if_unique_id_configured(
            updates=await self._async_moved(entry, host, port)
        )
        self._host = host
        self._port = port
        self.context["title_placeholders"] = {"host": host}
        return await self.async_step_zeroconf_confirm()

    async def async_step_zeroconf_confirm(
        self, user_input: dict[str, Any] | None = None
    ) -> ConfigFlowResult:
        """Ask before adding a discovered server."""
        if user_input is not None:
            return self.async_create_entry(
                title=_TITLE, data={CONF_HOST: self._host, CONF_PORT: self._port}
            )
        self._set_confirm_only()
        return self.async_show_form(
            step_id="zeroconf_confirm",
            description_placeholders={"host": self._host, "port": str(self._port)},
        )

    async def async_step_reconfigure(
        self, user_input: dict[str, Any] | None = None
    ) -> ConfigFlowResult:
        """Point an entry at the same server's new host or port."""
        entry = self._get_reconfigure_entry()
        errors: dict[str, str] = {}
        if user_input is not None:
            answer = await self._async_ask(user_input, errors)
            if answer is not None:
                server, address = answer
                await self.async_set_unique_id(server.id, raise_on_progress=False)
                self._abort_if_unique_id_mismatch(reason="wrong_server")
                return self.async_update_reload_and_abort(entry, data_updates=address)
        return self.async_show_form(
            step_id="reconfigure",
            data_schema=self.add_suggested_values_to_schema(
                _schema(entry.data[CONF_HOST], entry.data[CONF_PORT]), user_input
            ),
            errors=errors,
        )
