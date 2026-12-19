#include <dlfcn.h>
#include <stdio.h>
int main(int c,char**v){ void*h=dlopen(v[1],RTLD_NOW); if(!h){printf("dlopen FAIL %s\n",dlerror());return 1;} printf("dlopen OK\n"); fflush(stdout);
 if(c>2){ char*(*f)(void)=dlsym(h,"wsp_info"); char*s=f(); printf("wsp_info OK: %.60s...\n",s);} return 0;}
