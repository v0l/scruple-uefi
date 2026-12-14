#pragma once
#ifdef __cplusplus
extern "C" {
#endif
#define FE_TONEAREST 0
#define FE_DOWNWARD 1
#define FE_UPWARD 2
#define FE_TOWARDZERO 3
int fesetround(int);
int fegetround(void);
#ifdef __cplusplus
}
#endif
