#pragma once
#define RANDOMX_SHIM_NO_STDIO 1
#define printf(...) ((void)0)
#define fprintf(...) ((void)0)
#define stderr 0
#define stdout 0
#define fflush(x) ((void)0)
