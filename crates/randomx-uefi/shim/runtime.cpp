#include <stddef.h>
#include <stdint.h>
#include <new>
#include <string>

extern "C" {

void *uefi_alloc_data_pages(size_t size);
void *uefi_alloc_exec_pages(size_t size);
void uefi_free_pages(void *ptr, size_t size);
void *rx_heap_alloc(size_t size, size_t align);
void rx_heap_free(void *ptr);
void rx_fatal_halt(const char *msg);

void *malloc(size_t size) { return rx_heap_alloc(size, 16); }
void free(void *p) { rx_heap_free(p); }
void *calloc(size_t n, size_t sz) {
	void *p = rx_heap_alloc(n * sz, 16);
	if (p) {
		unsigned char *b = (unsigned char *)p;
		for (size_t i = 0; i < n * sz; ++i) b[i] = 0;
	}
	return p;
}
void abort(void) { rx_fatal_halt("abort"); }
void *rx_aligned_malloc(size_t size, size_t align) { return rx_heap_alloc(size, align); }
void rx_aligned_free_impl(void *p) { rx_heap_free(p); }
int atexit(void (*)(void)) { return 0; }
void __cxa_pure_virtual(void) { rx_fatal_halt("pure virtual"); }

int fesetround(int mode) {
	unsigned int csr;
	asm volatile("stmxcsr %0" : "=m"(csr));
	csr = (csr & ~0x6000u) | ((unsigned)mode << 13);
	asm volatile("ldmxcsr %0" : : "m"(csr));
	return 0;
}
int fegetround(void) {
	unsigned int csr;
	asm volatile("stmxcsr %0" : "=m"(csr));
	return (csr >> 13) & 3;
}

double sqrt(double x) {
	double r;
	asm("sqrtsd %1, %0" : "=x"(r) : "x"(x));
	return r;
}

}

void *operator new(size_t n) { return rx_heap_alloc(n, 16); }
void *operator new[](size_t n) { return rx_heap_alloc(n, 16); }
void operator delete(void *p) noexcept { rx_heap_free(p); }
void operator delete[](void *p) noexcept { rx_heap_free(p); }
void operator delete(void *p, size_t) noexcept { rx_heap_free(p); }
void operator delete[](void *p, size_t) noexcept { rx_heap_free(p); }

namespace std {
const nothrow_t nothrow{};
[[noreturn]] void rx_fatal(const char *msg) { rx_fatal_halt(msg); __builtin_unreachable(); }

void string::assign(const char *s, size_t n) {
	char *np = static_cast<char *>(operator new(n + 1));
	for (size_t i = 0; i < n; ++i) np[i] = s[i];
	np[n] = 0;
	if (p_) operator delete(p_);
	p_ = np;
	n_ = n;
}

bool string::operator==(const string &o) const {
	if (n_ != o.n_) return false;
	for (size_t i = 0; i < n_; ++i)
		if (p_[i] != o.p_[i]) return false;
	return true;
}
}
