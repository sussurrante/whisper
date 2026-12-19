#include <stdio.h>
int main(){ asm volatile("vpaddd %%ymm0,%%ymm0,%%ymm0":::"xmm0"); printf("avx2 insn executed\n"); }
