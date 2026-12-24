/* The endpoint's link, P1 as approved at Checkpoint K.
 *
 * Graded here, on a machine with no SPI controller and no radio:
 *
 *   - the committed configuration's link is WIRED (the default for every
 *     wired class; audit A-14), and every board profile reads the way the
 *     image reads it, naming its board model and, while that model is
 *     ASSUMED, the Needs item it waits on;
 *   - a wired endpoint brings up the W5500 (init, start, an address) and never
 *     touches the radio; a wireless one runs the Wi-Fi tier unchanged and
 *     never touches the W5500;
 *   - a wired pin map that breaks a rule (no INT line, a reserved pin, a pin
 *     shared with the audio path, a clock past the W5500's or the GPIO
 *     matrix's limit) is refused by name before anything is touched;
 *   - each way the controller can fail is reported by its own name.
 *
 * The fake Ethernet controller keeps its own log of calls, and the checks read
 * that log and the fake radio's, never the bring-up's account of itself. */

#include "chorus/endpoint_config.h"
#include "chorus/line_dac.h"
#include "chorus/link.h"
#include "fake_radio.h"
#include "harness.h"

#define NEEDS_ITEM "Your ESP32-S3 boards: module markings and a read-only chip report"

typedef struct {
    int inits;
    int starts;
    int waits;
    int init_refuses;
    int start_refuses;
    int address_never_arrives;
    chorus_eth_config_t given;
    uint32_t waited_ms;
} fake_ethernet_t;

static int fake_init(void *ctx, const chorus_eth_config_t *config)
{
    fake_ethernet_t *fake = ctx;
    fake->inits++;
    fake->given = *config;
    return fake->init_refuses ? -1 : 0;
}

static int fake_start(void *ctx)
{
    fake_ethernet_t *fake = ctx;
    fake->starts++;
    return fake->start_refuses ? -1 : 0;
}

static int fake_wait(void *ctx, uint32_t timeout_ms)
{
    fake_ethernet_t *fake = ctx;
    fake->waits++;
    fake->waited_ms = timeout_ms;
    return fake->address_never_arrives ? -1 : 0;
}

static chorus_ethernet_t fake_ethernet(fake_ethernet_t *fake)
{
    memset(fake, 0, sizeof(*fake));
    chorus_ethernet_t eth = {fake, fake_init, fake_start, fake_wait};
    return eth;
}

static chorus_endpoint_config_t committed;
static chorus_endpoint_config_t profiled;

static int load_committed(void)
{
    char detail[512];
    detail[0] = '\0';
    int ok = chorus_endpoint_config_load(&committed, chorus_endpoint_config_default_path(), detail,
                                         sizeof(detail)) == 0;
    chorus_check(ok, "the committed endpoint configuration loads: %s", detail);
    return ok;
}

static int load_profile(const char *name)
{
    char profile[1024];
    char relative[256];
    snprintf(relative, sizeof(relative), "firmware/boards/%s.conf", name);
    chorus_repo_path(profile, sizeof(profile), relative);
    char detail[512];
    detail[0] = '\0';
    int ok = chorus_endpoint_config_load_profile(&profiled, chorus_endpoint_config_default_path(),
                                                 profile, detail, sizeof(detail)) == 0;
    chorus_check(ok, "board profile %s loads over endpoint.conf: %s", name, detail);
    return ok;
}

static void the_committed_link_is_wired_and_the_board_is_named(void)
{
    chorus_section("the committed configuration: the wired default and the board");
    if (!load_committed()) {
        return;
    }
    chorus_check(committed.link.transport == CHORUS_TRANSPORT_WIRED,
                 "the committed link is `%s`, the default for every wired class",
                 chorus_transport_name(committed.link.transport));
    chorus_check(strcmp(committed.board.profile, "brick-s3-wired") == 0,
                 "endpoint.conf carries the default board profile: %s", committed.board.profile);
    chorus_check(committed.board.model_status == CHORUS_BOARD_ASSUMED &&
                     strcmp(committed.board.needs_item, NEEDS_ITEM) == 0,
                 "the board model \"%s\" is %s and names its Needs item \"%s\"",
                 committed.board.model, chorus_board_status_name(committed.board.model_status),
                 committed.board.needs_item);
    chorus_check(committed.eth.int_pin != CHORUS_PIN_NONE && committed.eth.int_pin == 6,
                 "the W5500's INT line is wired (GPIO%u)", committed.eth.int_pin);

    chorus_finding_t findings[32];
    size_t count = 0;
    chorus_endpoint_config_validate(&committed, findings, 32, &count);
    for (size_t i = 0; i < count; i++) {
        printf("  finding %s :: %s\n", findings[i].rule, findings[i].detail);
    }
    chorus_check(count == 0, "the committed configuration breaks no rule (%zu findings)", count);
}

static void every_profile_reads_as_the_image_reads_it(void)
{
    chorus_section("board profiles");
    if (load_profile("brick-s3-wired")) {
        chorus_check(profiled.link.transport == CHORUS_TRANSPORT_WIRED &&
                         strcmp(profiled.board.profile, "brick-s3-wired") == 0,
                     "brick-s3-wired: link %s", chorus_transport_name(profiled.link.transport));
        chorus_check(profiled.board.model_status == CHORUS_BOARD_ASSUMED &&
                         strcmp(profiled.board.needs_item, NEEDS_ITEM) == 0,
                     "brick-s3-wired: model \"%s\" %s, waiting on \"%s\"", profiled.board.model,
                     chorus_board_status_name(profiled.board.model_status),
                     profiled.board.needs_item);
    }
    if (load_profile("compact-s3-wifi")) {
        chorus_check(profiled.link.transport == CHORUS_TRANSPORT_WIRELESS &&
                         strcmp(profiled.board.profile, "compact-s3-wifi") == 0,
                     "compact-s3-wifi: link %s, the compact speakers' Wi-Fi tier (K91)",
                     chorus_transport_name(profiled.link.transport));
        chorus_check(profiled.link.power_save == CHORUS_WIFI_PS_NONE,
                     "compact-s3-wifi: the power save mode it sets is `%s`, from endpoint.conf",
                     chorus_wifi_ps_name(profiled.link.power_save));
        chorus_check(profiled.board.model_status == CHORUS_BOARD_ASSUMED &&
                         strcmp(profiled.board.needs_item, NEEDS_ITEM) == 0,
                     "compact-s3-wifi: model \"%s\" %s, waiting on \"%s\"", profiled.board.model,
                     chorus_board_status_name(profiled.board.model_status),
                     profiled.board.needs_item);
        chorus_finding_t findings[32];
        size_t count = 0;
        chorus_endpoint_config_validate(&profiled, findings, 32, &count);
        chorus_check(count == 0, "compact-s3-wifi breaks no rule (%zu findings)", count);
    }

    if (load_profile("devkitc-s3-louderhat-wired")) {
        chorus_check(profiled.link.transport == CHORUS_TRANSPORT_WIRED &&
                         profiled.board.model_status == CHORUS_BOARD_ASSUMED &&
                         strcmp(profiled.board.needs_item, NEEDS_ITEM) == 0,
                     "devkitc-s3-louderhat-wired: link %s, model \"%s\" %s",
                     chorus_transport_name(profiled.link.transport), profiled.board.model,
                     chorus_board_status_name(profiled.board.model_status));
        /* The reference board's Ethernet and audio pins, carried over. */
        chorus_check(profiled.eth.sclk == committed.eth.sclk &&
                         profiled.eth.int_pin == committed.eth.int_pin &&
                         profiled.eth.spi_clock_mhz == committed.eth.spi_clock_mhz &&
                         memcmp(&profiled.pins, &committed.pins, sizeof(profiled.pins)) == 0,
                     "devkitc-s3-louderhat-wired keeps the reference board's W5500 and "
                     "amplifier pins");
        const chorus_board_controls_t *c = &profiled.controls;
        chorus_check(c->play_pause == 1 && c->volume_up == 2 && c->volume_down == 4 &&
                         c->next == 7 && c->previous == 18,
                     "devkitc-s3-louderhat-wired: five buttons on GPIO1, 2, 4, 7 and 18");
        chorus_check(c->status_led == CHORUS_STATUS_LED_WS2812 && c->status_led_data == 47,
                     "devkitc-s3-louderhat-wired: a %s status light on GPIO%u",
                     chorus_status_led_name(c->status_led), (unsigned)c->status_led_data);
        chorus_check(c->mic_bclk == 40 && c->mic_ws == 39 && c->mic_din == 41 && c->mic_mute == 21,
                     "devkitc-s3-louderhat-wired: the microphone on GPIO40, 39, 41, its mute "
                     "switch on GPIO21");
        chorus_finding_t findings[32];
        size_t count = 0;
        chorus_endpoint_config_validate(&profiled, findings, 32, &count);
        for (size_t i = 0; i < count; i++) {
            printf("  finding %s :: %s\n", findings[i].rule, findings[i].detail);
        }
        chorus_check(count == 0, "devkitc-s3-louderhat-wired breaks no rule (%zu findings)", count);

        /* The controls are held to the pin rules and to their sets. */
        const struct {
            const char *what;
            uint32_t *pin;
            uint32_t value;
            const char *rule;
        } broken[] = {
            {"a button on the W5500's chip select", &profiled.controls.next, 10,
             "gpio-assigned-twice"},
            {"a button on the amplifier's power-down", &profiled.controls.play_pause, 17,
             "gpio-assigned-twice"},
            {"two buttons on one pin", &profiled.controls.volume_up, 1, "gpio-assigned-twice"},
            {"a button on a strapping pin", &profiled.controls.previous, 0,
             "gpio-is-a-strapping-pin"},
            {"the light on the octal PSRAM", &profiled.controls.status_led_data, 35,
             "gpio-reserved-for-octal-flash-or-psram"},
            {"the light with no pin", &profiled.controls.status_led_data, CHORUS_PIN_NONE,
             "status-led-half-wired"},
            {"a microphone with no data line", &profiled.controls.mic_din, CHORUS_PIN_NONE,
             "microphone-half-wired"},
            {"a microphone with no mute switch", &profiled.controls.mic_mute, CHORUS_PIN_NONE,
             "microphone-without-mute-switch"},
        };
        for (size_t i = 0; i < sizeof(broken) / sizeof(broken[0]); i++) {
            uint32_t was = *broken[i].pin;
            *broken[i].pin = broken[i].value;
            count = 0;
            chorus_endpoint_config_validate(&profiled, findings, 32, &count);
            int found = 0;
            for (size_t j = 0; j < count; j++) {
                found |= strcmp(findings[j].rule, broken[i].rule) == 0;
            }
            chorus_check(found, "%s is refused as %s", broken[i].what, broken[i].rule);
            *broken[i].pin = was;
        }
        profiled.controls.mic_bclk = profiled.controls.mic_ws = profiled.controls.mic_din =
            CHORUS_PIN_NONE;
        count = 0;
        chorus_endpoint_config_validate(&profiled, findings, 32, &count);
        chorus_check(count == 1 && strcmp(findings[0].rule, "mute-switch-without-microphone") == 0,
                     "a mute switch with no microphone is refused as "
                     "mute-switch-without-microphone");
    }

    if (load_profile("devkitc-s3-louderhat-twoway")) {
        chorus_check(profiled.link.transport == CHORUS_TRANSPORT_WIRED &&
                         profiled.board.model_status == CHORUS_BOARD_ASSUMED &&
                         strcmp(profiled.board.needs_item, NEEDS_ITEM) == 0 &&
                         profiled.board.flash_size_mb == 8,
                     "devkitc-s3-louderhat-twoway: link %s, model \"%s\" %s, %u MB flash",
                     chorus_transport_name(profiled.link.transport), profiled.board.model,
                     chorus_board_status_name(profiled.board.model_status),
                     (unsigned)profiled.board.flash_size_mb);
        /* The compact's modules, so the reference board's pins, carried over. */
        chorus_check(
            profiled.eth.sclk == committed.eth.sclk && profiled.eth.mosi == committed.eth.mosi &&
                profiled.eth.miso == committed.eth.miso && profiled.eth.cs == committed.eth.cs &&
                profiled.eth.int_pin == committed.eth.int_pin &&
                profiled.eth.rst == committed.eth.rst &&
                profiled.eth.spi_clock_mhz == committed.eth.spi_clock_mhz &&
                memcmp(&profiled.pins, &committed.pins, sizeof(profiled.pins)) == 0,
            "devkitc-s3-louderhat-twoway keeps the reference board's W5500 and "
            "amplifier pins");
        /* K68: a hidden pairing button and a rear status light only. */
        const chorus_board_controls_t *c = &profiled.controls;
        chorus_check(c->pairing == 1 && c->play_pause == CHORUS_PIN_NONE &&
                         c->volume_up == CHORUS_PIN_NONE && c->volume_down == CHORUS_PIN_NONE &&
                         c->next == CHORUS_PIN_NONE && c->previous == CHORUS_PIN_NONE,
                     "devkitc-s3-louderhat-twoway: the pairing button on GPIO%u and no other",
                     (unsigned)c->pairing);
        chorus_check(c->status_led == CHORUS_STATUS_LED_WS2812 && c->status_led_data == 47,
                     "devkitc-s3-louderhat-twoway: a %s status light on GPIO%u",
                     chorus_status_led_name(c->status_led), (unsigned)c->status_led_data);
        chorus_check(c->mic_bclk == CHORUS_PIN_NONE && c->mic_ws == CHORUS_PIN_NONE &&
                         c->mic_din == CHORUS_PIN_NONE && c->mic_mute == CHORUS_PIN_NONE,
                     "devkitc-s3-louderhat-twoway: no microphone");
        chorus_finding_t findings[32];
        size_t count = 0;
        chorus_endpoint_config_validate(&profiled, findings, 32, &count);
        for (size_t i = 0; i < count; i++) {
            printf("  finding %s :: %s\n", findings[i].rule, findings[i].detail);
        }
        chorus_check(count == 0, "devkitc-s3-louderhat-twoway breaks no rule (%zu findings)",
                     count);

        /* The pairing button is held to the pin rules as every control is. */
        const struct {
            const char *what;
            uint32_t value;
            const char *rule;
        } broken[] = {
            {"the pairing button on the status light's pin", 47, "gpio-assigned-twice"},
            {"the pairing button on the W5500's interrupt", 6, "gpio-assigned-twice"},
            {"the pairing button on a strapping pin", 0, "gpio-is-a-strapping-pin"},
        };
        for (size_t i = 0; i < sizeof(broken) / sizeof(broken[0]); i++) {
            profiled.controls.pairing = broken[i].value;
            count = 0;
            chorus_endpoint_config_validate(&profiled, findings, 32, &count);
            int found = 0;
            for (size_t j = 0; j < count; j++) {
                found |= strcmp(findings[j].rule, broken[i].rule) == 0;
            }
            chorus_check(found, "%s is refused as %s", broken[i].what, broken[i].rule);
        }
        profiled.controls.pairing = 1;
    }

    if (load_profile("devkitc-s3-pcm5102-sub")) {
        chorus_check(profiled.link.transport == CHORUS_TRANSPORT_WIRED &&
                         profiled.board.model_status == CHORUS_BOARD_ASSUMED &&
                         strcmp(profiled.board.needs_item, NEEDS_ITEM) == 0 &&
                         profiled.board.flash_size_mb == 8 && profiled.pins.octal_psram,
                     "devkitc-s3-pcm5102-sub: link %s, model \"%s\" %s, %u MB flash",
                     chorus_transport_name(profiled.link.transport), profiled.board.model,
                     chorus_board_status_name(profiled.board.model_status),
                     (unsigned)profiled.board.flash_size_mb);
        /* The DevKitC and the WIZ850io at the compact's pins; the DAC on its
         * I2S pins, with no I2C and its mute on the power-down pin. */
        chorus_check(
            profiled.eth.sclk == committed.eth.sclk && profiled.eth.mosi == committed.eth.mosi &&
                profiled.eth.miso == committed.eth.miso && profiled.eth.cs == committed.eth.cs &&
                profiled.eth.int_pin == committed.eth.int_pin &&
                profiled.eth.rst == committed.eth.rst &&
                profiled.eth.spi_clock_mhz == committed.eth.spi_clock_mhz &&
                profiled.pins.bclk == committed.pins.bclk &&
                profiled.pins.ws == committed.pins.ws &&
                profiled.pins.dout == committed.pins.dout &&
                profiled.pins.mclk == CHORUS_PIN_NONE &&
                profiled.pins.amp_power_down == committed.pins.amp_power_down,
            "devkitc-s3-pcm5102-sub keeps the reference board's W5500, I2S and power-down pins");
        chorus_check(profiled.board.audio_output == CHORUS_AUDIO_OUTPUT_LINE_DAC &&
                         profiled.pins.sda == CHORUS_PIN_NONE &&
                         profiled.pins.scl == CHORUS_PIN_NONE,
                     "devkitc-s3-pcm5102-sub: plays through %s, with no I2C",
                     chorus_audio_output_name(profiled.board.audio_output));
        chorus_check(profiled.board.output_delay_frames == CHORUS_LINE_DAC_GROUP_DELAY_FRAMES &&
                         committed.board.output_delay_frames == 0,
                     "devkitc-s3-pcm5102-sub: an output delay of %u frames, the PCM5102A's "
                     "filter (the reference board's is %u)",
                     (unsigned)profiled.board.output_delay_frames,
                     (unsigned)committed.board.output_delay_frames);
        /* K69: a pairing button, a status light, a level and a phase knob. */
        const chorus_board_controls_t *c = &profiled.controls;
        chorus_check(c->pairing == 1 && c->play_pause == CHORUS_PIN_NONE &&
                         c->volume_up == CHORUS_PIN_NONE && c->volume_down == CHORUS_PIN_NONE &&
                         c->next == CHORUS_PIN_NONE && c->previous == CHORUS_PIN_NONE,
                     "devkitc-s3-pcm5102-sub: the pairing button on GPIO%u and no other",
                     (unsigned)c->pairing);
        chorus_check(c->knob_level == 2 && c->knob_phase == 4,
                     "devkitc-s3-pcm5102-sub: the level knob on GPIO%u, the phase knob on GPIO%u",
                     (unsigned)c->knob_level, (unsigned)c->knob_phase);
        chorus_check(c->status_led == CHORUS_STATUS_LED_WS2812 && c->status_led_data == 47 &&
                         c->mic_bclk == CHORUS_PIN_NONE && c->mic_mute == CHORUS_PIN_NONE,
                     "devkitc-s3-pcm5102-sub: a %s status light on GPIO%u, no microphone",
                     chorus_status_led_name(c->status_led), (unsigned)c->status_led_data);
        chorus_finding_t findings[32];
        size_t count = 0;
        chorus_endpoint_config_validate(&profiled, findings, 32, &count);
        for (size_t i = 0; i < count; i++) {
            printf("  finding %s :: %s\n", findings[i].rule, findings[i].detail);
        }
        chorus_check(count == 0, "devkitc-s3-pcm5102-sub breaks no rule (%zu findings)", count);

        /* What a line DAC and its knobs are held to. */
        const struct {
            const char *what;
            uint32_t knob_level;
            uint32_t sda;
            uint32_t delay;
            uint32_t wire;
            const char *rule;
        } broken[] = {
            {"the level knob on GPIO11, not an ADC1 input", 11, CHORUS_PIN_NONE, 22, 32,
             "knob-not-on-adc1"},
            {"the level knob on the pairing button's pin", 1, CHORUS_PIN_NONE, 22, 32,
             "gpio-assigned-twice"},
            {"the level knob on the W5500's interrupt", 6, CHORUS_PIN_NONE, 22, 32,
             "gpio-assigned-twice"},
            {"an I2C data pin on a line DAC", 2, 8, 22, 32, "line-dac-with-a-control-bus"},
            {"no output delay for the line DAC's filter", 2, CHORUS_PIN_NONE, 0, 32,
             "line-dac-output-delay-not-the-datasheets"},
            {"24-bit slots on the wire, 48 bit clocks a frame", 2, CHORUS_PIN_NONE, 22, 24,
             "bclk-ratio-unsupported-by-line-dac"},
        };
        for (size_t i = 0; i < sizeof(broken) / sizeof(broken[0]); i++) {
            chorus_endpoint_config_t bad = profiled;
            bad.controls.knob_level = broken[i].knob_level;
            bad.pins.sda = broken[i].sda;
            bad.board.output_delay_frames = broken[i].delay;
            bad.clock.wire_slot_bit_width = broken[i].wire;
            count = 0;
            chorus_endpoint_config_validate(&bad, findings, 32, &count);
            int found = 0;
            for (size_t j = 0; j < count; j++) {
                found |= strcmp(findings[j].rule, broken[i].rule) == 0;
            }
            chorus_check(found, "%s is refused as %s", broken[i].what, broken[i].rule);
        }

        /* An amplifier still needs its I2C: the line DAC's exemption is its own. */
        chorus_endpoint_config_t amp = profiled;
        amp.board.audio_output = CHORUS_AUDIO_OUTPUT_AMPLIFIER;
        amp.board.output_delay_frames = 0;
        count = 0;
        chorus_endpoint_config_validate(&amp, findings, 32, &count);
        int unrouted = 0;
        for (size_t j = 0; j < count; j++) {
            unrouted |= strcmp(findings[j].rule, "audio-pin-not-routed") == 0;
        }
        chorus_check(unrouted, "an amplifier with no I2C pins is refused as audio-pin-not-routed");
    }

    if (load_profile("qemu-s3-openeth")) {
        chorus_check(profiled.link.transport == CHORUS_TRANSPORT_EMULATED &&
                         strcmp(profiled.board.profile, "qemu-s3-openeth") == 0,
                     "qemu-s3-openeth: link %s", chorus_transport_name(profiled.link.transport));
        chorus_check(profiled.board.audio_output == CHORUS_AUDIO_OUTPUT_NONE,
                     "qemu-s3-openeth: plays through %s",
                     chorus_audio_output_name(profiled.board.audio_output));
        chorus_check(profiled.board.model_status == CHORUS_BOARD_CONFIRMED &&
                         !profiled.pins.octal_psram,
                     "qemu-s3-openeth: model \"%s\" %s, quad PSRAM, not octal",
                     profiled.board.model, chorus_board_status_name(profiled.board.model_status));
        chorus_finding_t findings[32];
        size_t count = 0;
        chorus_endpoint_config_validate(&profiled, findings, 32, &count);
        chorus_check(count == 0, "qemu-s3-openeth breaks no rule (%zu findings)", count);
    }

    /* A profile may set only board keys, and only keys the base carries. */
    char detail[512];
    static char base[32768];
    FILE *file = fopen(chorus_endpoint_config_default_path(), "rb");
    size_t read = file ? fread(base, 1, sizeof(base) - 1, file) : 0;
    if (file) {
        fclose(file);
    }
    base[read] = '\0';
    chorus_check(chorus_endpoint_config_parse_profile(&profiled, "endpoint.conf", base, "smuggled",
                                                      "board_profile = x\nespidf_version = v9\n",
                                                      detail, sizeof(detail)) != 0 &&
                     strstr(detail, "espidf_version") != NULL,
                 "a profile that sets a platform key is refused by name: %s", detail);
    chorus_check(chorus_endpoint_config_parse_profile(&profiled, "endpoint.conf", base, "smuggled",
                                                      "board_profile = x\nlink_wifi_secret = s\n",
                                                      detail, sizeof(detail)) != 0,
                 "a profile that carries a credential is refused: %s", detail);
    chorus_check(chorus_endpoint_config_parse_profile(&profiled, "endpoint.conf", base, "smuggled",
                                                      "board_profile = x\npin_eth_nope = 4\n",
                                                      detail, sizeof(detail)) != 0,
                 "a profile that sets a key the base does not carry is refused: %s", detail);
}

static void a_wired_endpoint_never_touches_the_radio(void)
{
    chorus_section("wired: the W5500, never the radio");
    fake_ethernet_t eth_log;
    chorus_ethernet_t eth = fake_ethernet(&eth_log);
    fake_radio_t radio_log;
    fake_radio_init(&radio_log);
    chorus_radio_t radio = fake_radio(&radio_log);
    chorus_link_report_t report;
    chorus_bring_up_status_t status = chorus_link_bring_up(&committed.link, &committed.eth,
                                                           &committed.pins, &eth, &radio, &report);
    chorus_check(status == CHORUS_BRING_UP_OK && report.link_up, "the wired link comes up: %s",
                 report.detail);
    chorus_check(eth_log.inits == 1 && eth_log.starts == 1 && eth_log.waits == 1,
                 "the W5500 was initialised, started and waited on once each (%d, %d, %d)",
                 eth_log.inits, eth_log.starts, eth_log.waits);
    chorus_check(eth_log.given.int_pin == committed.eth.int_pin &&
                     eth_log.given.cs == committed.eth.cs &&
                     eth_log.waited_ms == committed.eth.address_timeout_ms,
                 "the controller was given the committed wiring (INT GPIO%u, CS GPIO%u) and the "
                 "committed address timeout (%u ms)",
                 eth_log.given.int_pin, eth_log.given.cs, eth_log.waited_ms);
    chorus_check(radio_log.event_count == 0 && radio_log.joins == 0 && !report.radio_touched,
                 "the radio saw nothing: %zu events, %zu joins", radio_log.event_count,
                 radio_log.joins);
    chorus_check(report.wifi.status == CHORUS_WIFI_NOT_WIRELESS && !report.wifi.bound_publishable,
                 "and no wireless claim is made about a wired endpoint (%s)",
                 chorus_wifi_status_name(report.wifi.status));
}

static void a_wireless_endpoint_never_touches_the_w5500(void)
{
    chorus_section("wireless: the Wi-Fi tier, never the W5500");
    if (!load_profile("compact-s3-wifi")) {
        return;
    }
    chorus_wifi_config_t link = profiled.link;
    link.ssid_known = 1;
    snprintf(link.ssid, sizeof(link.ssid), "chorus-test-network");
    link.secret_known = 1;
    snprintf(link.secret, sizeof(link.secret), "a-secret-that-is-not-in-this-repository");

    fake_ethernet_t eth_log;
    chorus_ethernet_t eth = fake_ethernet(&eth_log);
    fake_radio_t radio_log;
    fake_radio_init(&radio_log);
    chorus_radio_t radio = fake_radio(&radio_log);
    chorus_link_report_t report;
    chorus_bring_up_status_t status =
        chorus_link_bring_up(&link, &profiled.eth, &profiled.pins, &eth, &radio, &report);
    chorus_check(status == CHORUS_BRING_UP_OK && radio_log.joins == 1 &&
                     radio_log.power_save == CHORUS_WIFI_PS_NONE,
                 "the Wi-Fi tier comes up as before, modem sleep off: %s", report.detail);
    chorus_check(eth_log.inits == 0 && eth_log.starts == 0 && eth_log.waits == 0 &&
                     !report.ethernet_touched,
                 "the W5500 saw nothing (%d inits, %d starts, %d waits)", eth_log.inits,
                 eth_log.starts, eth_log.waits);

    /* As shipped, with the credentials declared unknown: refused by name,
     * still without the W5500. */
    fake_radio_init(&radio_log);
    status =
        chorus_link_bring_up(&profiled.link, &profiled.eth, &profiled.pins, &eth, &radio, &report);
    chorus_check(status == CHORUS_BRING_UP_WIRELESS_DOWN &&
                     report.wifi.status == CHORUS_WIFI_CREDENTIAL_UNKNOWN && eth_log.inits == 0,
                 "the shipped Wi-Fi profile refuses to join on unknown credentials: %s",
                 report.wifi.detail);
}

/* Goal 14: the emulator's board. Its link is a third arm, and the two real
 * ones are untouched by it. */
static void an_emulated_endpoint_touches_neither_the_radio_nor_a_w5500_rule(void)
{
    chorus_section("emulated: the emulator's controller, never the radio");
    if (!load_profile("qemu-s3-openeth")) {
        return;
    }
    fake_ethernet_t eth_log;
    chorus_ethernet_t eth = fake_ethernet(&eth_log);
    fake_radio_t radio_log;
    fake_radio_init(&radio_log);
    chorus_radio_t radio = fake_radio(&radio_log);
    chorus_link_report_t report;

    /* A W5500 wiring that a wired link refuses outright: the emulated link has
     * no pins, so none of it is read. */
    chorus_eth_config_t no_wiring = profiled.eth;
    no_wiring.int_pin = CHORUS_PIN_NONE;
    no_wiring.sclk = CHORUS_PIN_NONE;
    no_wiring.spi_clock_mhz = 0;
    chorus_bring_up_status_t status =
        chorus_link_bring_up(&profiled.link, &no_wiring, &profiled.pins, &eth, &radio, &report);
    chorus_check(status == CHORUS_BRING_UP_OK && report.link_up &&
                     report.transport == CHORUS_TRANSPORT_EMULATED,
                 "the emulated link comes up: %s", report.detail);
    chorus_check(strstr(report.detail, "link=emulated phy=openeth") != NULL &&
                     strstr(report.detail, "w5500") == NULL,
                 "and says which controller it is, not the W5500");
    chorus_check(eth_log.inits == 1 && eth_log.starts == 1 && eth_log.waits == 1 &&
                     eth_log.waited_ms == profiled.eth.address_timeout_ms &&
                     report.ethernet_touched,
                 "the bound controller was initialised, started and waited on once each, for the "
                 "committed %u ms",
                 eth_log.waited_ms);
    chorus_check(radio_log.event_count == 0 && radio_log.joins == 0 && !report.radio_touched,
                 "the radio saw nothing: %zu events, %zu joins", radio_log.event_count,
                 radio_log.joins);
    chorus_check(report.wifi.status == CHORUS_WIFI_NOT_WIRELESS && !report.wifi.bound_publishable,
                 "and no wireless claim is made about an emulated endpoint (%s)",
                 chorus_wifi_status_name(report.wifi.status));

    /* Its failures carry the names a wired link's do. */
    const struct {
        int init, start, address;
        chorus_bring_up_status_t want;
    } cases[] = {
        {1, 0, 0, CHORUS_BRING_UP_ETH_INIT_REFUSED},
        {0, 1, 0, CHORUS_BRING_UP_ETH_START_REFUSED},
        {0, 0, 1, CHORUS_BRING_UP_NO_ADDRESS},
    };
    for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); i++) {
        eth = fake_ethernet(&eth_log);
        eth_log.init_refuses = cases[i].init;
        eth_log.start_refuses = cases[i].start;
        eth_log.address_never_arrives = cases[i].address;
        status = chorus_link_bring_up(&profiled.link, &profiled.eth, &profiled.pins, &eth, &radio,
                                      &report);
        chorus_check(status == cases[i].want && !report.link_up &&
                         strstr(report.detail, "link=emulated") != NULL,
                     "emulated: %s is reported as itself, link down: %s",
                     chorus_bring_up_status_name(cases[i].want), report.detail);
    }

    /* The one rule it has. */
    chorus_eth_config_t no_time = profiled.eth;
    no_time.address_timeout_ms = 0;
    eth = fake_ethernet(&eth_log);
    status = chorus_link_bring_up(&profiled.link, &no_time, &profiled.pins, &eth, &radio, &report);
    chorus_check(status == CHORUS_BRING_UP_CONFIG_REFUSED && eth_log.inits == 0 &&
                     strstr(report.detail, "link-address-timeout-is-zero") != NULL,
                 "an address timeout of zero is refused, nothing touched: %s", report.detail);
}

static int has_rule(const chorus_finding_t *findings, size_t count, const char *rule)
{
    for (size_t i = 0; i < count; i++) {
        if (strcmp(findings[i].rule, rule) == 0) {
            return 1;
        }
    }
    return 0;
}

/* No speaker's profile can switch its amplifier off, and the emulator cannot
 * be asked to drive one. */
static void only_the_emulated_board_plays_through_nothing(void)
{
    chorus_section("board_audio_output");
    static chorus_finding_t findings[32];
    size_t count = 0;
    chorus_check(committed.board.audio_output == CHORUS_AUDIO_OUTPUT_AMPLIFIER,
                 "the committed board plays through its %s",
                 chorus_audio_output_name(committed.board.audio_output));

    static chorus_endpoint_config_t config;
    const chorus_transport_t speakers[] = {CHORUS_TRANSPORT_WIRED, CHORUS_TRANSPORT_WIRELESS};
    for (size_t i = 0; i < 2; i++) {
        config = committed;
        config.link.transport = speakers[i];
        config.board.audio_output = CHORUS_AUDIO_OUTPUT_NONE;
        count = 0;
        chorus_endpoint_config_validate(&config, findings, 32, &count);
        chorus_check(has_rule(findings, count, "no-audio-output-on-a-speaker"),
                     "a %s board that declares board_audio_output = none is refused by name",
                     chorus_transport_name(speakers[i]));
    }
    config = committed;
    config.link.transport = CHORUS_TRANSPORT_EMULATED;
    count = 0;
    chorus_endpoint_config_validate(&config, findings, 32, &count);
    chorus_check(has_rule(findings, count, "emulated-link-with-an-amplifier"),
                 "an emulated board that declares an amplifier is refused by name");

    char detail[512];
    static char base[32768];
    FILE *file = fopen(chorus_endpoint_config_default_path(), "rb");
    size_t read = file ? fread(base, 1, sizeof(base) - 1, file) : 0;
    if (file) {
        fclose(file);
    }
    base[read] = '\0';
    chorus_check(chorus_endpoint_config_parse_profile(&config, "endpoint.conf", base, "odd",
                                                      "board_profile = x\nboard_audio_output = "
                                                      "loud\n",
                                                      detail, sizeof(detail)) != 0 &&
                     strstr(detail, "board_audio_output") != NULL,
                 "a value that is neither is refused by name: %s", detail);
}

/* The emulated board's server: the gateway of its address lease, at the
 * committed port. The addresses here are RFC 5737 documentation addresses. */
static void the_emulated_server_is_the_gateway_at_the_configured_port(void)
{
    chorus_section("emulated: where the server is");
    char out[64];
    chorus_check(chorus_link_emulated_server("192.0.2.2", "127.0.0.1:4010", out, sizeof(out)) ==
                         0 &&
                     strcmp(out, "192.0.2.2:4010") == 0,
                 "the gateway and the configured port: %s", out);
    chorus_check(
        chorus_link_emulated_server("192.0.2.2", committed.server_address, out, sizeof(out)) == 0 &&
            strncmp(out, "192.0.2.2:", 10) == 0 &&
            strcmp(out + 10, strrchr(committed.server_address, ':') + 1) == 0,
        "from the committed server_address %s: %s", committed.server_address, out);
    const struct {
        const char *gateway;
        const char *configured;
        const char *what;
    } bad[] = {
        {"", "127.0.0.1:4010", "no gateway"},
        {"0.0.0.0", "127.0.0.1:4010", "the unset address"},
        {"gateway.example", "127.0.0.1:4010", "a name"},
        {"192.0.2.2:80", "127.0.0.1:4010", "a gateway with a port in it"},
        {"192.0.2.2", "127.0.0.1", "a configured address with no port"},
        {"192.0.2.2", "127.0.0.1:", "an empty port"},
        {"192.0.2.2", "127.0.0.1:http", "a port that is not a number"},
    };
    for (size_t i = 0; i < sizeof(bad) / sizeof(bad[0]); i++) {
        snprintf(out, sizeof(out), "untouched");
        chorus_check(
            chorus_link_emulated_server(bad[i].gateway, bad[i].configured, out, sizeof(out)) != 0 &&
                out[0] == '\0',
            "%s is refused and names no server", bad[i].what);
    }
    char small[12];
    chorus_check(chorus_link_emulated_server("192.0.2.2", "127.0.0.1:4010", small, sizeof(small)) !=
                         0 &&
                     small[0] == '\0',
                 "a result that does not fit is refused, not cut short");
    chorus_check(chorus_link_emulated_server(NULL, "127.0.0.1:4010", out, sizeof(out)) != 0 &&
                     chorus_link_emulated_server("192.0.2.2", NULL, out, sizeof(out)) != 0,
                 "a missing argument is refused");
}

static void refused(const char *what, chorus_eth_config_t eth, const char *rule)
{
    fake_ethernet_t eth_log;
    chorus_ethernet_t ethernet = fake_ethernet(&eth_log);
    fake_radio_t radio_log;
    fake_radio_init(&radio_log);
    chorus_radio_t radio = fake_radio(&radio_log);
    chorus_link_report_t report;
    chorus_bring_up_status_t status =
        chorus_link_bring_up(&committed.link, &eth, &committed.pins, &ethernet, &radio, &report);
    chorus_check(status == CHORUS_BRING_UP_CONFIG_REFUSED && strstr(report.detail, rule) != NULL &&
                     eth_log.inits == 0 && radio_log.event_count == 0,
                 "%s is refused as %s, nothing touched: %s", what, rule, report.detail);
}

static void a_wired_pin_map_that_breaks_a_rule_is_refused_by_name(void)
{
    chorus_section("wired pin rules");
    chorus_eth_config_t eth = committed.eth;
    eth.int_pin = CHORUS_PIN_NONE;
    refused("a W5500 without its INT line", eth, "w5500-int-not-wired");

    eth = committed.eth;
    eth.cs = 30;
    refused("a chip select on a flash and PSRAM pin", eth, "gpio-reserved-for-flash-and-psram");

    eth = committed.eth;
    eth.int_pin = 35;
    refused("an INT line on an octal PSRAM pin", eth, "gpio-reserved-for-octal-flash-or-psram");

    eth = committed.eth;
    eth.cs = committed.pins.bclk;
    refused("a chip select shared with the I2S bit clock", eth, "gpio-assigned-twice");

    eth = committed.eth;
    eth.miso = eth.mosi;
    refused("MISO and MOSI on one pin", eth, "gpio-assigned-twice");

    eth = committed.eth;
    eth.sclk = CHORUS_PIN_NONE;
    refused("an unrouted SPI clock", eth, "w5500-spi-pin-not-routed");

    eth = committed.eth;
    eth.spi_clock_mhz = 81;
    refused("an SPI clock past the W5500's 80 MHz", eth, "w5500-spi-clock-out-of-range");

    eth = committed.eth;
    eth.spi_clock_mhz = 60;
    eth.cs = 7;
    refused("60 MHz through the GPIO matrix", eth, "spi-clock-above-gpio-matrix-limit");

    /* It keeps four findings; past that it says that there may be more. */
    refused("one fault", eth, "(1 finding; nothing was touched)");
    eth = committed.eth;
    eth.sclk = eth.mosi = eth.miso = eth.cs = eth.int_pin = CHORUS_PIN_NONE;
    refused("five pins not routed", eth, "(at least 4 findings; nothing was touched)");

    eth = committed.eth;
    eth.spi_clock_mhz = 80;
    chorus_finding_t findings[16];
    size_t count = 0;
    chorus_link_validate(&committed.link, &eth, &committed.pins, findings, 16, &count);
    chorus_check(count == 0, "80 MHz on the SPI2 IO_MUX pins (10 to 13) is allowed (%zu findings)",
                 count);

    eth = committed.eth;
    eth.rst = CHORUS_PIN_NONE;
    count = 0;
    chorus_link_validate(&committed.link, &eth, &committed.pins, findings, 16, &count);
    chorus_check(count == 0, "a reset line the board ties (none) is allowed (%zu findings)", count);

    /* A wireless link drives no W5500 pin, so none of those rules apply. */
    chorus_wifi_config_t wireless = committed.link;
    wireless.transport = CHORUS_TRANSPORT_WIRELESS;
    eth = committed.eth;
    eth.int_pin = CHORUS_PIN_NONE;
    count = 0;
    chorus_link_validate(&wireless, &eth, &committed.pins, findings, 16, &count);
    chorus_check(count == 0, "a wireless link is not held to the W5500's wiring (%zu findings)",
                 count);
}

static void each_controller_failure_has_its_own_name(void)
{
    chorus_section("controller failures");
    const struct {
        int init, start, address;
        chorus_bring_up_status_t want;
    } cases[] = {
        {1, 0, 0, CHORUS_BRING_UP_ETH_INIT_REFUSED},
        {0, 1, 0, CHORUS_BRING_UP_ETH_START_REFUSED},
        {0, 0, 1, CHORUS_BRING_UP_NO_ADDRESS},
    };
    for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); i++) {
        fake_ethernet_t eth_log;
        chorus_ethernet_t eth = fake_ethernet(&eth_log);
        eth_log.init_refuses = cases[i].init;
        eth_log.start_refuses = cases[i].start;
        eth_log.address_never_arrives = cases[i].address;
        fake_radio_t radio_log;
        fake_radio_init(&radio_log);
        chorus_radio_t radio = fake_radio(&radio_log);
        chorus_link_report_t report;
        chorus_bring_up_status_t status = chorus_link_bring_up(
            &committed.link, &committed.eth, &committed.pins, &eth, &radio, &report);
        chorus_check(status == cases[i].want && !report.link_up && radio_log.event_count == 0,
                     "%s is reported as itself, link down, radio untouched: %s",
                     chorus_bring_up_status_name(cases[i].want), report.detail);
    }
    const chorus_bring_up_status_t all[] = {
        CHORUS_BRING_UP_OK,
        CHORUS_BRING_UP_CONFIG_REFUSED,
        CHORUS_BRING_UP_ETH_INIT_REFUSED,
        CHORUS_BRING_UP_ETH_START_REFUSED,
        CHORUS_BRING_UP_NO_ADDRESS,
        CHORUS_BRING_UP_WIRELESS_DOWN,
    };
    int distinct = 1;
    for (size_t i = 0; i < 6; i++) {
        for (size_t j = i + 1; j < 6; j++) {
            if (strcmp(chorus_bring_up_status_name(all[i]), chorus_bring_up_status_name(all[j])) ==
                0) {
                distinct = 0;
            }
        }
    }
    chorus_check(distinct, "every link status has its own name");
}

int main(void)
{
    if (load_committed()) {
        the_committed_link_is_wired_and_the_board_is_named();
        every_profile_reads_as_the_image_reads_it();
        a_wired_endpoint_never_touches_the_radio();
        a_wireless_endpoint_never_touches_the_w5500();
        an_emulated_endpoint_touches_neither_the_radio_nor_a_w5500_rule();
        only_the_emulated_board_plays_through_nothing();
        the_emulated_server_is_the_gateway_at_the_configured_port();
        a_wired_pin_map_that_breaks_a_rule_is_refused_by_name();
        each_controller_failure_has_its_own_name();
    }
    return chorus_test_report("test_link");
}
