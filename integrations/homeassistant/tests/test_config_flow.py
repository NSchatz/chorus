"""The config flow: user, zeroconf, reconfigure, duplicates and failures."""

from __future__ import annotations

import asyncio
from ipaddress import ip_address
from unittest.mock import patch

from homeassistant.config_entries import (
    SOURCE_IGNORE,
    SOURCE_USER,
    SOURCE_ZEROCONF,
    ConfigEntryState,
)
from homeassistant.const import CONF_HOST, CONF_PORT
from homeassistant.core import HomeAssistant
from homeassistant.data_entry_flow import FlowResultType
from homeassistant.helpers.service_info.zeroconf import ZeroconfServiceInfo
import pytest
from pytest_homeassistant_custom_component.common import MockConfigEntry

from custom_components.chorus.config_flow import ChorusConfigFlow, read_host
from custom_components.chorus.const import DEFAULT_PORT, DOMAIN

from .conftest import SERVER_ID, wait_for
from .fake_server import FakeChorusServer

OTHER = (
    b'{"v":2,"t":"server","id":"another-server","software":"0.18.0",'
    b'"catalogs":[1,2],"announce_origins":[]}'
)
CATALOG_1 = b'{"v":1,"t":"server","id":"old-server","software":"0.9.0","catalogs":[1]}'


def discovery(port: int, properties: dict[str, str]) -> ZeroconfServiceInfo:
    return ZeroconfServiceInfo(
        ip_address=ip_address("127.0.0.1"),
        ip_addresses=[ip_address("127.0.0.1")],
        hostname="chorus.local.",
        name="chorus._chorus-ctl._tcp.local.",
        port=port,
        properties=properties,
        type="_chorus-ctl._tcp.local.",
    )


async def test_user_flow(hass: HomeAssistant, server: FakeChorusServer) -> None:
    result = await hass.config_entries.flow.async_init(
        DOMAIN, context={"source": SOURCE_USER}
    )
    assert result["type"] is FlowResultType.FORM
    assert result["step_id"] == "user"
    assert result["errors"] == {}
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
    )
    assert result["type"] is FlowResultType.CREATE_ENTRY
    assert result["title"] == "chorus"
    assert result["data"] == {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
    assert result["result"].unique_id == SERVER_ID
    # Tested before it was configured: who the server is, then its state.
    assert server.requests[:2] == ["GET /api/server", "GET /api/state"]
    await hass.async_block_till_done()


@pytest.mark.parametrize(
    ("fault", "error"),
    [
        ("down", "cannot_connect"),
        ("catalog-1", "unsupported_catalog"),
        ("no-server-route", "unsupported_catalog"),
        ("another-name", "name_refused"),
        ("not-chorus", "invalid_response"),
        ("bad-state", "invalid_response"),
    ],
)
async def test_user_flow_errors_then_recovers(
    hass: HomeAssistant, server: FakeChorusServer, fault: str, error: str
) -> None:
    good = server.server_bytes
    port = server.port
    if fault == "down":
        await server.stop()
    elif fault == "catalog-1":
        server.server_bytes = CATALOG_1
    elif fault == "no-server-route":
        server.server_status = 404
    elif fault == "another-name":
        server.server_status = 421
    elif fault == "not-chorus":
        server.server_bytes = b"<html>a router's page</html>"
    else:
        server.state_status = 500
    result = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_USER},
        data={CONF_HOST: "127.0.0.1", CONF_PORT: port},
    )
    assert result["type"] is FlowResultType.FORM
    assert result["errors"] == {"base": error}

    # The fault is fixed and the same flow finishes.
    if fault == "down":
        await server.start(port)
    server.server_bytes = good
    server.server_status = 200
    server.state_status = 200
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_HOST: "127.0.0.1", CONF_PORT: port}
    )
    assert result["type"] is FlowResultType.CREATE_ENTRY
    await hass.async_block_till_done()


@pytest.mark.parametrize(
    ("typed", "host", "port"),
    [
        ("192.0.2.10", "192.0.2.10", DEFAULT_PORT),
        (" 192.0.2.10 ", "192.0.2.10", DEFAULT_PORT),
        ("192.0.2.10. ", "192.0.2.10", DEFAULT_PORT),
        ("192.0.2.10:4021", "192.0.2.10", 4021),
        ("chorus.local", "chorus.local", DEFAULT_PORT),
        ("chorus/", "chorus", DEFAULT_PORT),
        ("http://192.0.2.10", "192.0.2.10", DEFAULT_PORT),
        ("http://192.0.2.10:4021/app/#/rooms", "192.0.2.10", 4021),
        ("HTTP://Chorus.Local:4021", "chorus.local", 4021),
        ("2001:db8::5", "2001:db8::5", DEFAULT_PORT),
        ("[2001:db8::5]", "2001:db8::5", DEFAULT_PORT),
        ("[2001:db8::5]:4021", "2001:db8::5", 4021),
        ("http://[2001:db8::5]:4021/", "2001:db8::5", 4021),
    ],
)
def test_a_host_is_read_as_people_type_it(typed: str, host: str, port: int) -> None:
    assert read_host(typed, DEFAULT_PORT) == (host, port)


@pytest.mark.parametrize(
    "typed", [" 127.0.0.1 ", "127.0.0.1:{port}", "http://127.0.0.1:{port}/app/"]
)
async def test_user_flow_takes_a_host_as_it_is_typed(
    hass: HomeAssistant, server: FakeChorusServer, typed: str
) -> None:
    """The entry holds the host and the port alone, whatever they came in."""
    port = DEFAULT_PORT if "{port}" in typed else server.port
    result = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_USER},
        data={CONF_HOST: typed.format(port=server.port), CONF_PORT: port},
    )
    assert result["type"] is FlowResultType.CREATE_ENTRY
    assert result["data"] == {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
    assert result["result"].unique_id == SERVER_ID
    await hass.async_block_till_done()


@pytest.mark.parametrize(
    ("typed", "error"),
    [
        ("", "invalid_host"),
        ("the chorus server", "invalid_host"),
        ("192.0.2.10:control", "invalid_host"),
        ("192.0.2.10:99999", "invalid_host"),
        ("someone@192.0.2.10", "invalid_host"),
        ("ftp://192.0.2.10", "invalid_host"),
        ("fe80::1%eth0]", "invalid_host"),
        ("https://chorus.example/app/", "https_host"),
    ],
)
async def test_a_host_that_cannot_be_read_is_said_on_its_field(
    hass: HomeAssistant,
    server: FakeChorusServer,
    setup: MockConfigEntry,
    typed: str,
    error: str,
) -> None:
    """In the form and in Reconfigure: nothing is asked, and the form stays open."""
    asked = server.requests.count("GET /api/server")
    user = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_USER},
        data={CONF_HOST: typed, CONF_PORT: DEFAULT_PORT},
    )
    reconfigure = await setup.start_reconfigure_flow(hass)
    reconfigure = await hass.config_entries.flow.async_configure(
        reconfigure["flow_id"], {CONF_HOST: typed, CONF_PORT: DEFAULT_PORT}
    )
    for result in (user, reconfigure):
        assert result["type"] is FlowResultType.FORM
        assert result["errors"] == {CONF_HOST: error}
    assert server.requests.count("GET /api/server") == asked

    # The same form then takes the address as it is.
    result = await hass.config_entries.flow.async_configure(
        reconfigure["flow_id"],
        {CONF_HOST: f"http://127.0.0.1:{server.port}", CONF_PORT: DEFAULT_PORT},
    )
    assert result["reason"] == "reconfigure_successful"
    assert setup.data == {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
    await hass.async_block_till_done()


async def test_user_flow_aborts_on_a_server_already_set_up(
    hass: HomeAssistant, server: FakeChorusServer, setup: MockConfigEntry
) -> None:
    result = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_USER},
        data={CONF_HOST: "127.0.0.1", CONF_PORT: server.port},
    )
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "already_configured"
    assert setup.data[CONF_HOST] == "127.0.0.1"


@pytest.mark.parametrize("txt", [{"v": "2", "id": SERVER_ID}, {"v": "2"}])
async def test_zeroconf_flow(
    hass: HomeAssistant, server: FakeChorusServer, txt: dict[str, str]
) -> None:
    """With the id in the TXT record, or fetched from the server without it."""
    result = await hass.config_entries.flow.async_init(
        DOMAIN, context={"source": SOURCE_ZEROCONF}, data=discovery(server.port, txt)
    )
    assert result["type"] is FlowResultType.FORM
    assert result["step_id"] == "zeroconf_confirm"
    assert result["description_placeholders"] == {
        "host": "127.0.0.1",
        "port": str(server.port),
    }
    result = await hass.config_entries.flow.async_configure(result["flow_id"], {})
    assert result["type"] is FlowResultType.CREATE_ENTRY
    assert result["data"] == {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
    assert result["result"].unique_id == SERVER_ID
    await hass.async_block_till_done()


@pytest.mark.parametrize("txt", [{"v": "2", "id": SERVER_ID}, {"v": "2"}])
async def test_zeroconf_updates_the_address_of_an_existing_entry(
    hass: HomeAssistant, server: FakeChorusServer, txt: dict[str, str]
) -> None:
    """The server moved: its entry follows it instead of a second one appearing."""
    before = FakeChorusServer(server.state_bytes)
    await before.start()
    entry = MockConfigEntry(
        domain=DOMAIN,
        unique_id=SERVER_ID,
        data={CONF_HOST: "127.0.0.1", CONF_PORT: before.port},
    )
    entry.add_to_hass(hass)
    await before.stop()
    result = await hass.config_entries.flow.async_init(
        DOMAIN, context={"source": SOURCE_ZEROCONF}, data=discovery(server.port, txt)
    )
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "already_configured"
    assert entry.data == {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
    assert len(hass.config_entries.async_entries(DOMAIN)) == 1
    await hass.async_block_till_done()


@pytest.mark.parametrize("answer", ["who it is", "busy", "not to that name"])
@pytest.mark.parametrize("txt", [{"v": "2", "id": SERVER_ID}, {"v": "2"}])
async def test_zeroconf_keeps_an_address_where_the_server_still_answers(
    hass: HomeAssistant,
    server: FakeChorusServer,
    setup: MockConfigEntry,
    txt: dict[str, str],
    answer: str,
) -> None:
    """The same id answers at another address as well: the entry stays where it is.

    A server that is busy, or does not answer to the name it is asked by, is still
    at its address.
    """
    other = FakeChorusServer(server.state_bytes)
    await other.start()
    server.refuse_connections = answer == "busy"
    if answer == "not to that name":
        server.server_status = 421
    try:
        result = await hass.config_entries.flow.async_init(
            DOMAIN, context={"source": SOURCE_ZEROCONF}, data=discovery(other.port, txt)
        )
        assert result["type"] is FlowResultType.ABORT
        assert result["reason"] == "already_configured"
        await hass.async_block_till_done()
        assert setup.data == {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
        assert setup.state is ConfigEntryState.LOADED
        assert server.subscribers == 1
        assert other.subscribers == 0
    finally:
        await other.stop()


@pytest.mark.parametrize("found", ["nothing", "another server"])
async def test_zeroconf_does_not_follow_to_where_the_server_does_not_answer(
    hass: HomeAssistant, server: FakeChorusServer, entry: MockConfigEntry, found: str
) -> None:
    """The server is away, and what is discovered is not it: the address is kept."""
    home = server.port
    await server.stop()
    other = FakeChorusServer(server.state_bytes, server_bytes=OTHER)
    await other.start()
    try:
        port = other.port
        if found == "nothing":
            await other.stop()
        result = await hass.config_entries.flow.async_init(
            DOMAIN,
            context={"source": SOURCE_ZEROCONF},
            data=discovery(port, {"v": "2", "id": SERVER_ID}),
        )
        assert result["type"] is FlowResultType.ABORT
        assert result["reason"] == "already_configured"
        assert entry.data == {CONF_HOST: "127.0.0.1", CONF_PORT: home}
    finally:
        await other.stop()


async def test_zeroconf_at_the_known_address_retries_the_entry(
    hass: HomeAssistant, server: FakeChorusServer, entry: MockConfigEntry
) -> None:
    """Home Assistant started first: the advertisement is what ends the waiting."""
    server.refuse_connections = True
    assert not await hass.config_entries.async_setup(entry.entry_id)
    assert entry.state is ConfigEntryState.SETUP_RETRY
    server.refuse_connections = False
    result = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_ZEROCONF},
        data=discovery(server.port, {"v": "2", "id": SERVER_ID}),
    )
    assert result["reason"] == "already_configured"
    await hass.async_block_till_done()
    assert entry.state is ConfigEntryState.LOADED


async def test_what_a_person_types_does_not_wait_for_a_discovery(
    hass: HomeAssistant, server: FakeChorusServer
) -> None:
    """The same server was discovered, and nobody has answered that yet."""
    found = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_ZEROCONF},
        data=discovery(server.port, {"v": "2", "id": SERVER_ID}),
    )
    assert found["step_id"] == "zeroconf_confirm"
    result = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_USER},
        data={CONF_HOST: "127.0.0.1", CONF_PORT: server.port},
    )
    assert result["type"] is FlowResultType.CREATE_ENTRY
    assert hass.config_entries.flow.async_progress() == []
    await hass.async_block_till_done()


async def test_reconfigure_does_not_wait_for_a_discovery(
    hass: HomeAssistant, server: FakeChorusServer, setup: MockConfigEntry
) -> None:
    """A discovery of the same server is still asking an address that is slow.

    What a person typed meanwhile stays, whatever the discovery then finds out.
    """
    asking, slow = asyncio.Event(), asyncio.Event()

    async def is_at(
        _flow: ChorusConfigFlow, _server_id: str | None, _host: str, port: int
    ) -> bool:
        asking.set()
        await slow.wait()
        # Gone from the address the entry had, and at the discovered one.
        return port != server.port

    typed = FakeChorusServer(server.state_bytes)
    await typed.start()
    try:
        with patch.object(ChorusConfigFlow, "_async_is_at", is_at):
            found = hass.async_create_task(
                hass.config_entries.flow.async_init(
                    DOMAIN,
                    context={"source": SOURCE_ZEROCONF},
                    data=discovery(9, {"v": "2", "id": SERVER_ID}),
                )
            )
            await asking.wait()
            result = await setup.start_reconfigure_flow(hass)
            result = await hass.config_entries.flow.async_configure(
                result["flow_id"], {CONF_HOST: "127.0.0.1", CONF_PORT: typed.port}
            )
            assert result["reason"] == "reconfigure_successful"
            slow.set()
            assert (await found)["reason"] == "already_configured"
        assert setup.data == {CONF_HOST: "127.0.0.1", CONF_PORT: typed.port}
        await hass.async_block_till_done()
        await wait_for(lambda: typed.subscribers == 1)
        assert await hass.config_entries.async_unload(setup.entry_id)
        await wait_for(lambda: typed.subscribers == 0)
    finally:
        await typed.stop()


async def test_zeroconf_leaves_an_ignored_server_ignored(
    hass: HomeAssistant, server: FakeChorusServer
) -> None:
    entry = MockConfigEntry(domain=DOMAIN, unique_id=SERVER_ID, source=SOURCE_IGNORE)
    entry.add_to_hass(hass)
    result = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_ZEROCONF},
        data=discovery(server.port, {"v": "2", "id": SERVER_ID}),
    )
    assert result["reason"] == "already_configured"
    assert entry.data == {}
    assert server.requests == []


@pytest.mark.parametrize(
    ("fault", "reason"),
    [("down", "cannot_connect"), ("catalog-1", "unsupported_catalog")],
)
async def test_zeroconf_aborts_on_a_server_it_cannot_use(
    hass: HomeAssistant, server: FakeChorusServer, fault: str, reason: str
) -> None:
    port = server.port
    if fault == "down":
        await server.stop()
    else:
        server.server_bytes = CATALOG_1
    result = await hass.config_entries.flow.async_init(
        DOMAIN,
        context={"source": SOURCE_ZEROCONF},
        data=discovery(port, {"v": "1", "id": "old-server"}),
    )
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == reason


async def test_reconfigure(
    hass: HomeAssistant, server: FakeChorusServer, setup: MockConfigEntry
) -> None:
    """The same server answers on another port: the entry is pointed at it."""
    moved = FakeChorusServer(server.state_bytes)
    await moved.start()
    try:
        result = await setup.start_reconfigure_flow(hass)
        assert result["type"] is FlowResultType.FORM
        assert result["step_id"] == "reconfigure"
        result = await hass.config_entries.flow.async_configure(
            result["flow_id"], {CONF_HOST: "127.0.0.1", CONF_PORT: moved.port}
        )
        assert result["type"] is FlowResultType.ABORT
        assert result["reason"] == "reconfigure_successful"
        assert setup.data == {CONF_HOST: "127.0.0.1", CONF_PORT: moved.port}
        await hass.async_block_till_done()
        # The entry was reloaded against the new address.
        await wait_for(lambda: moved.subscribers == 1)
        assert await hass.config_entries.async_unload(setup.entry_id)
        await wait_for(lambda: moved.subscribers == 0)
    finally:
        await moved.stop()


async def test_reconfigure_errors_and_refuses_another_server(
    hass: HomeAssistant, server: FakeChorusServer, setup: MockConfigEntry
) -> None:
    result = await setup.start_reconfigure_flow(hass)
    server.state_status = 500
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
    )
    assert result["type"] is FlowResultType.FORM
    assert result["errors"] == {"base": "invalid_response"}

    server.state_status = 200
    server.server_bytes = OTHER
    result = await hass.config_entries.flow.async_configure(
        result["flow_id"], {CONF_HOST: "127.0.0.1", CONF_PORT: server.port}
    )
    assert result["type"] is FlowResultType.ABORT
    assert result["reason"] == "wrong_server"
    assert setup.unique_id == SERVER_ID
