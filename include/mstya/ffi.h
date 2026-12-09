#ifndef MSTYA_FFI_H
#define MSTYA_FFI_H
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Constants only; the ABI uses fixed-width integers, never enum types. */
enum {
    MSTYA_ABI_VERSION = 1,
    MSTYA_MAX_QUADS = 256,
    MSTYA_MAX_THEME_BYTES = 8192,
    MSTYA_MAX_PNG_BYTES = 2 * 1024 * 1024,
    MSTYA_OK = 0, MSTYA_BAD_ABI = 1, MSTYA_BAD_POINTER = 2,
    MSTYA_BAD_SIZE = 3, MSTYA_BAD_VALUE = 4, MSTYA_WRONG_PHASE = 5,
    MSTYA_WRONG_GENERATION = 6, MSTYA_OUT_OF_ORDER = 7,
    MSTYA_INVALID_VITALS = 8, MSTYA_BUSY = 9, MSTYA_INTERNAL = 10,
    MSTYA_STALE = 11, MSTYA_EXHAUSTED = 12
};
enum {
    MSTYA_BEGIN_LOAD = 1, MSTYA_LOAD_SUCCEEDED = 2, MSTYA_LOAD_FAILED = 3,
    MSTYA_NEW_GAME = 4, MSTYA_MAIN_MENU = 5, MSTYA_SUSPEND = 6
};
enum { MSTYA_ALIVE = 1, MSTYA_IN_COMBAT = 2, MSTYA_SNEAKING = 4 };

typedef struct MstyaSnapshot {
    uint64_t generation, sequence;
    float health, health_max, magicka, magicka_max, stamina, stamina_max;
    uint32_t flags, reserved;
} MstyaSnapshot;

typedef struct MstyaQuad {
    float x, y, width, height;
    uint8_t rgba[4]; /* straight alpha, sRGB-style color bytes; not premultiplied */
} MstyaQuad;

typedef struct MstyaFrame {
    uint64_t generation, revision;
    uint32_t count, reserved;
    MstyaQuad quads[MSTYA_MAX_QUADS];
} MstyaFrame;

/* Process-lifetime singleton. Call from initialized native threads only.
 * All pointer arguments must reference aligned, live, correctly sized memory.
 * Inputs may not be modified; outputs must have exclusive access until return.
 * No foreign pointers are retained. Null/misalignment checks do not validate
 * arbitrary non-null addresses. No exceptions may cross this interface.
 * Only OK permits using output data. No callback/reentry is supported. */
uint32_t mstya_abi_version(void);
/* Additive ABI v1 extension: UTF-8 bytes, not a NUL-terminated string.
 * error_line is required, zero for file-wide errors. On failure theme stays unchanged.
 * Call at startup or from a non-Present task; safe with concurrent frame reads. */
uint32_t mstya_set_theme(uint32_t abi, const uint8_t* data, uint32_t bytes,
                         uint32_t* error_line);
/* Atomic CPU theme + PNG replacement. Missing/invalid PNG leaves old bundle.
 * PNG may be null only with png_bytes == 0. ABI structs are unchanged. */
uint32_t mstya_set_theme_bundle(uint32_t abi, const uint8_t* data, uint32_t bytes,
                                const uint8_t* png, uint32_t png_bytes, uint32_t* error_line);
uint32_t mstya_transition(uint32_t abi, uint32_t event, uint64_t* generation);
uint32_t mstya_publish(uint32_t abi, const MstyaSnapshot* snapshot, uint32_t bytes);
uint32_t mstya_get_frame(uint32_t abi, uint32_t width, uint32_t height,
                         MstyaFrame* out, uint32_t bytes);
/* Advisory check only, not a synchronization lease across draw submission. */
uint32_t mstya_frame_is_current(uint32_t abi, uint64_t generation, uint64_t revision);

#ifdef __cplusplus
}
#define MSTYA_STATIC_ASSERT(c, m) static_assert(c, m)
#define MSTYA_ALIGNOF(t) alignof(t)
#else
#define MSTYA_STATIC_ASSERT(c, m) _Static_assert(c, m)
#define MSTYA_ALIGNOF(t) _Alignof(t)
#endif
MSTYA_STATIC_ASSERT(sizeof(void*) == 8, "64-bit ABI required");
MSTYA_STATIC_ASSERT(sizeof(float) == 4, "32-bit float required");
MSTYA_STATIC_ASSERT(sizeof(MstyaSnapshot) == 48, "snapshot ABI size");
MSTYA_STATIC_ASSERT(MSTYA_ALIGNOF(MstyaSnapshot) == 8, "snapshot ABI alignment");
MSTYA_STATIC_ASSERT(offsetof(MstyaSnapshot, health) == 16, "snapshot ABI offset");
MSTYA_STATIC_ASSERT(offsetof(MstyaSnapshot, flags) == 40, "snapshot ABI offset");
MSTYA_STATIC_ASSERT(sizeof(MstyaQuad) == 20, "quad ABI size");
MSTYA_STATIC_ASSERT(MSTYA_ALIGNOF(MstyaQuad) == 4, "quad ABI alignment");
MSTYA_STATIC_ASSERT(offsetof(MstyaQuad, rgba) == 16, "quad ABI offset");
MSTYA_STATIC_ASSERT(sizeof(MstyaFrame) == 5144, "frame ABI size");
MSTYA_STATIC_ASSERT(MSTYA_ALIGNOF(MstyaFrame) == 8, "frame ABI alignment");
MSTYA_STATIC_ASSERT(offsetof(MstyaFrame, quads) == 24, "frame ABI offset");
#undef MSTYA_STATIC_ASSERT
#undef MSTYA_ALIGNOF
#endif
