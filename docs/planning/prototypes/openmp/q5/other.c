#include <omp.h>
int other_sum(int n){ long s=0;
#pragma omp parallel for reduction(+:s) num_threads(4)
for(int i=0;i<n;i++) s+=i; return (int)(s%1000003); }
