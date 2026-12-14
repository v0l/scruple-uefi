#pragma once
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
void *malloc(size_t);
void free(void *);
void *calloc(size_t, size_t);
void abort(void);
static inline void *_mm_malloc(size_t size, size_t align) {
	extern void *rx_aligned_malloc(size_t, size_t);
	return rx_aligned_malloc(size, align);
}
static inline void _mm_free(void *p) {
	extern void rx_aligned_free_impl(void *);
	rx_aligned_free_impl(p);
}
#ifdef __cplusplus
}
#endif
