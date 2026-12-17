#pragma once
#include <stdbool.h>
#include <stdint.h>

// The Rune window and Swift callbacks share the main thread.
typedef struct {
    void (*save)(uint16_t page, uint8_t surah, uint16_t ayah);
    void (*begin)(uint8_t surah, uint16_t first, uint16_t last);
    void (*stop)(void);
} HifzHost;

bool hifz_run(HifzHost host, uint16_t page, uint8_t surah, uint16_t ayah);
void hifz_event(const char *json);
