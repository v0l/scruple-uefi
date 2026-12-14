#include <stddef.h>
#include <stdint.h>
#include "virtual_memory.h"

extern void *uefi_alloc_exec_pages(size_t size);
extern void *uefi_alloc_data_pages(size_t size);
extern void uefi_free_pages(void *ptr, size_t size);

void *allocMemoryPages(size_t bytes) {
	return uefi_alloc_exec_pages(bytes);
}

void setPagesRW(void *ptr, size_t bytes) {
	(void)ptr;
	(void)bytes;
}

void setPagesRX(void *ptr, size_t bytes) {
	(void)ptr;
	(void)bytes;
}

void setPagesRWX(void *ptr, size_t bytes) {
	(void)ptr;
	(void)bytes;
}

void *allocLargePagesMemory(size_t bytes) {
	return uefi_alloc_data_pages(bytes);
}

void freePagedMemory(void *ptr, size_t bytes) {
	uefi_free_pages(ptr, bytes);
}
