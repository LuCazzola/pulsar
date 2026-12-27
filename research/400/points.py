"""Check the points of reviewer-2 in #400 from their table: thousands of tokens / right files for each question.
Columns: today, today again, short, short again, page."""
import random,statistics as S,math
T="""29.3/7 25.5/7 15.7/6 15.2/7 36.0/7
46.5/24 48.5/24 26.2/24 25.8/22 56.2/23
25.0/10 28.7/5 25.4/10 22.0/10 36.5/6
26.8/5 21.6/5 18.6/5 15.3/5 25.6/5
40.5/13 34.7/16 14.3/14 26.9/11 28.8/13
60.5/16 56.2/16 27.7/16 25.6/14 54.8/13
21.7/5 20.7/5 14.3/5 15.2/4 32.3/5
38.0/7 42.0/8 23.2/7 21.4/9 51.2/9
36.0/12 35.8/11 22.3/11 23.6/12 42.5/13
32.1/21 43.8/21 20.5/22 31.3/21 52.6/24"""
R=[[tuple(map(float,c.split('/'))) for c in l.split()] for l in T.splitlines()]
print('files',[sum(r[i][1] for r in R) for i in range(5)])
base=[(r[0][0]+r[1][0])/2 for r in R]
def ch(f): return [100*(f(r)/b-1) for r,b in zip(R,base)]
sh=ch(lambda r:(r[2][0]+r[3][0])/2)
for n,v in dict(short=sh,s1=ch(lambda r:r[2][0]),s2=ch(lambda r:r[3][0]),page=ch(lambda r:r[4][0])).items(): print(n,round(S.median(v),1),[round(x) for x in v])
print('today2/today1',round(S.median(100*(r[1][0]/r[0][0]-1) for r in R),1))
random.seed(1); m=sorted(S.median(random.choices(sh,k=10)) for _ in range(20000)); print('boot',m[500],m[19499],'share<=-30',sum(x<=-30 for x in m)/20000)
d=[(r[2][1]+r[3][1]-r[0][1]-r[1][1])/2 for r in R]; print('file diff',d,sum(d))
b=sorted(sum(random.choices(d,k=10)) for _ in range(20000)); print('boot files',b[500],b[19499],'share>=0',sum(x>=0 for x in b)/20000)
P=lambda z:.5*math.erfc(z/2**.5)
dd=[r[0][1]-r[1][1] for r in R]
for n,sd in (('files independent',3.0),('by question',(sum(x*x for x in dd)/2)**.5)): print(n,sd,'P(gain>=7 vs mean of two)',P(7/(sd*1.5**.5)), 'at 6.5',P(6.5/(sd*1.5**.5)))
print('15% x 23.1%',.15*23.1)
