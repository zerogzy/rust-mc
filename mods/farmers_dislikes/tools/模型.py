"""把农夫琐事2 的老鼠、麻雀、稻草人模型（反编译出来的 createBodyLayer）导成 mods/farmers_dislikes/data/models.txt。

用法：python mods/farmers_dislikes/tools/模型.py <输出文件>
认不得的写法直接报错退出，不写文件。
"""
import re,sys,math
src=r'C:/Users/12953/Documents/CraftSim/资源库/farmers_dislikes/反编译源码/cn/eugene/farmersdislikes/client/model/'
out=['# 农夫琐事2 三个 Model 类的 createBodyLayer（mods/farmers_dislikes/tools/模型.py 生成，格式见 client/model.rs）']
def num(e):
    e=re.sub(r'\(float\)\s*','',e).replace('Math.PI','math.pi'); e=re.sub(r'([\d.])F\b',r'\1',e)
    return '%g'%round(eval(e),6)
for f,n in(('RatModel','rat'),('SparrowModel','sparrow'),('ScarecrowModel','scarecrow')):
    s=open(src+f+'.java',encoding='utf-8').read()
    w,h=re.search(r'LayerDefinition\.create\(mesh, (\d+), (\d+)\)',s).groups()
    out.append(f'layer {n} {w} {h}')
    names={}
    body=s[s.index('createBodyLayer'):s.index('LayerDefinition.create(mesh')]
    for v in re.findall(r'PartDefinition (\w+) = (?:mesh\.getRoot|mesh)\b',body): names[v]='-'
    for st in body.split(';'):
        m=re.search(r'(?:PartDefinition (\w+) = )?(\w+)\.addOrReplaceChild\(\s*"(\w+)",(.*)\)\s*$',st,re.S)
        if not m:
            assert 'addOrReplaceChild' not in st,st
            continue
        var,par,name,rest=m.groups()
        p=re.search(r'PartPose\.(offsetAndRotation|offset)\((.*)\)\s*$',rest,re.S)
        if p: v=[num(x) for x in re.split(r',',p[2])]; v+=['0']*(6-len(v))
        else:
            assert 'PartPose.ZERO' in rest; v=['0']*6
        assert len(v)==6
        out.append(f'part {name} {names[par]} '+' '.join(v))
        if var: names[var]=name
        for u,t,b in re.findall(r'\.texOffs\((\d+), (\d+)\)\s*\.addBox\(((?:[^()]|\([^()]*\))*)\)',rest):
            a=[x.strip() for x in b.split(',')]
            g=re.search(r'new CubeDeformation\((.*)\)',a[6]); g=num(g[1]) if g else '0'
            out.append(f'box {u} {t} '+' '.join(num(x) for x in a[:6])+f' {g} 0')
        assert rest.count('addBox')==len(re.findall(r'\.texOffs\(\d+, \d+\)\s*\.addBox',rest))
open(sys.argv[1],'w',encoding='utf-8',newline='\n').write('\n'.join(out)+'\n')
