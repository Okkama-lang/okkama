/* An ABI-1 library with the optional extras export (#1321): it records what the host hands over. */
#include "okkama_ext.h"
#include <stdio.h>

static unsigned calls;
static uint32_t size, revision;

uint32_t okkama_extension_attach(const okk_extras *extras) {
    calls++;
    /* A table without its whole header is no table: stay on ABI 1. */
    if (extras && extras->size >= sizeof(okk_extras)) {
        size = extras->size;
        revision = extras->revision;
    }
    return OKK_OK;
}

static uint32_t report(okk_call *c, const okk_slot *args, okk_slot *out) {
    (void)args;
    char text[80];
    int len = snprintf(text, sizeof text, "attach calls %u size %u revision %u", calls, size, revision);
    return c->host->text_new(c, (const uint8_t *)text, (size_t)len, out);
}

static const okk_export exports[] = {{"attach@0::report/0", "() -> string", "", report, NULL}};
const okk_extension okkama_extension = {
    OKKAMA_EXT_ABI, sizeof(okk_extension), "attach", exports, 1, NULL, 0
};
