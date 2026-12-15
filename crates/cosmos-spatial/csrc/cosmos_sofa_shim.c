/* Thin C shim over libmysofa so the Rust side never mirrors libmysofa's struct layout. */
#include <stddef.h>
#include "mysofa.h"

struct MYSOFA_HRTF *cosmos_sofa_load_file(const char *path, int *err) {
    struct MYSOFA_HRTF *h = mysofa_load(path, err);
    if (!h) return NULL;
    *err = mysofa_check(h);
    if (*err != MYSOFA_OK) { mysofa_free(h); return NULL; }
    mysofa_tospherical(h);
    return h;
}

struct MYSOFA_HRTF *cosmos_sofa_load_bytes(const char *data, size_t size, int *err) {
    struct MYSOFA_HRTF *h = mysofa_load_data(data, size, err);
    if (!h) return NULL;
    *err = mysofa_check(h);
    if (*err != MYSOFA_OK) { mysofa_free(h); return NULL; }
    mysofa_tospherical(h);
    return h;
}

void cosmos_sofa_dims(const struct MYSOFA_HRTF *h, unsigned *m, unsigned *r, unsigned *n) {
    *m = h->M; *r = h->R; *n = h->N;
}

float cosmos_sofa_samplerate(const struct MYSOFA_HRTF *h) {
    return h->DataSamplingRate.elements > 0 ? h->DataSamplingRate.values[0] : 0.0f;
}

/* IR array, M*R*N floats */
const float *cosmos_sofa_ir(const struct MYSOFA_HRTF *h, unsigned *count) {
    *count = h->DataIR.elements; return h->DataIR.values;
}

/* Source positions, spherical: azimuth deg (CCW, +left), elevation deg, radius m; M*3 */
const float *cosmos_sofa_positions(const struct MYSOFA_HRTF *h, unsigned *count) {
    *count = h->SourcePosition.elements; return h->SourcePosition.values;
}

/* Delays in samples: 1*R or M*R elements */
const float *cosmos_sofa_delays(const struct MYSOFA_HRTF *h, unsigned *count) {
    *count = h->DataDelay.elements; return h->DataDelay.values;
}

/* Attribute lookup (e.g. "License", "Title"); NULL if missing */
const char *cosmos_sofa_attribute(const struct MYSOFA_HRTF *h, const char *name) {
    return mysofa_getAttribute(h->attributes, (char *)name);
}

void cosmos_sofa_free(struct MYSOFA_HRTF *h) { mysofa_free(h); }
