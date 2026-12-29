import json,glob,re,collections,os
c=collections.defaultdict(lambda:[0,0]); d=collections.defaultdict(list)
for f in sorted(glob.glob('late-*-*-*.log')):
    b,w=re.match(r'late-(\w+)-(\w+)-',f).groups()
    s=open(f).read(); j=json.loads(s[s.index('{'):s.rindex('}')+1])
    def walk(x):
        for sp in x.get('specs',[]):
            for t in sp['tests']:
                for r in t['results']:
                    k=(b,w,sp['title'][:50]); c[k][1]+=1; d[k].append(r['duration'])
                    if r['status']!='passed':
                        c[k][0]+=1
                        for e in r.get('errors',[])[:4]:
                            m=re.sub(r'\x1b\[\d+m','',e.get('message',''))
                            errs[(b,w,sp['title'][:30],re.sub(r'\s+',' ',m)[:110])]+=1
        for y in x.get('suites',[]): walk(y)
    errs=globals().setdefault('errs',collections.Counter())
    for x in j['suites']: walk(x)
for k,v in sorted(c.items(),key=lambda x:(x[0][2],x[0])):
    if any(c[(b,k[1],k[2])][0] for b in('main','ours')): print(k,'failed %d of %d'%tuple(v),'median ms',sorted(d[k])[len(d[k])//2])
for k,v in sorted(errs.items(),key=lambda x:(x[0][2],x[0][3],x[0])): print(v,k)

print('compares with stored pictures, ms:')
for b in ('main','ours'): print(b, [round(x) for x in d[(b,'all','compares with stored pictures')]])
print('whole suite, seconds:')
for f in sorted(glob.glob('late-*-*-*.log')):
    s=open(f).read(); j=json.loads(s[s.index('{'):s.rindex('}')+1]); print(f, round(j['stats']['duration']/1000,1), j['stats']['unexpected'], 'failed', s.count('is still moving'), 'still moving', s.count('consecutive stable'), 'not stable')
