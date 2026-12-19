import subprocess,sys,re,struct
so=sys.argv[1]
# read .init_array entries (relocated via R_X86_64_RELATIVE addends)
rel=subprocess.run(['readelf','-rW',so],capture_output=True,text=True).stdout
sec=subprocess.run(['readelf','-SW',so],capture_output=True,text=True).stdout
m=re.search(r'\.init_array\s+\w+\s+([0-9a-f]+)\s+[0-9a-f]+\s+([0-9a-f]+)',sec)
a=int(m.group(1),16); sz=int(m.group(2),16)
targets=[]
for l in rel.splitlines():
    p=l.split()
    if len(p)>=4 and p[2]=='R_X86_64_RELATIVE':
        off=int(p[0],16)
        if a<=off<a+sz: targets.append(int(p[3],16))
print(f"{so}: .init_array size={sz} entries={sz//8} resolved={len(targets)}")
dis=subprocess.run(['objdump','-d','--no-show-raw-insn','-C',so],capture_output=True,text=True).stdout
# build function map
funcs={}
cur=None
for l in dis.splitlines():
    mm=re.match(r'^([0-9a-f]+) <(.*)>:$',l)
    if mm: cur=int(mm.group(1),16); funcs[cur]=[mm.group(2),[]]; continue
    if cur is not None and l.startswith(' '): funcs[cur][1].append(l)
vex=re.compile(r'\b(v[a-z0-9]+)\s.*(ymm|xmm)|\bvzeroupper\b|\bshlx|\bsarx|\bshrx|\bbextr|\bpdep|\bpext|\bandn\b|\bvfmadd|\bvcvtph2ps')
for t in targets:
    f=funcs.get(t)
    if not f: print(hex(t),'?'); continue
    bad=[x for x in f[1] if re.search(r'\t?\s(v[a-z0-9]+\s|shlx|shrx|sarx|bzhi|andn|mulx|rorx|blsi|blsr|tzcnt|lzcnt)',x)]
    print(f"{hex(t)} {f[0][:60]:60s} insns={len(f[1])} avx/bmi-ish={len(bad)}")
