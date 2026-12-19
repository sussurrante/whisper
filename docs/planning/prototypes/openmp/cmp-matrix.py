import hashlib,glob,os,collections,re,json
def raw(p):
    s=open(p,'rb').read().strip().splitlines()
    if not s: return None
    s=s[-1]
    try: a=s.index(b'"result":')+9; b=s.rindex(b',"diag":')
    except ValueError: return b'ERR:'+s[:80]
    return s[a:b]
g=collections.defaultdict(dict)
for v in ['off','libomp','gomp']:
    for p in sorted(glob.glob(f'results/id-{v}/*-t*.json')):
        n=os.path.basename(p)[:-5]; path,rest=n.split('-',1)
        g[rest][(v,path)]=raw(p)
bad=0; rows=[]
for k in sorted(g):
    vals=g[k]; hs={kk:(hashlib.sha256(x).hexdigest()[:12] if x else 'EMPTY') for kk,x in vals.items()}
    uniq=set(hs.values()); n=len(vals)
    rows.append((k,n,len(uniq),sorted(uniq)[0]))
    if len(uniq)!=1 or 'EMPTY' in uniq: bad+=1; print('MISMATCH',k,hs)
for r in rows: print('%-34s files=%d distinct=%d hash=%s'%r)
print('groups',len(rows),'bad',bad)
