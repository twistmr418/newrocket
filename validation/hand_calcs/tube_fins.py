#!/usr/bin/env python3
"""Peak wall bending moment in a set of tube fins, over (force x radius).

Tube fins that touch are glued to the body and to each other. This frame
model (straight beam pieces, stiff against stretching) loads every tube with
the same force spread evenly round it, takes the worst direction, and prints
the factors used by `tube_fin_moment_factor` in nr-core's strength module.
Needs numpy. A single tube has an exact answer, checked first.
"""
import numpy as np
def k_of(n, glued=True, m=48, EA_ratio=1e4):
    Rb_plus=1/np.sin(np.pi/n)  # tube centre distance, tube radius 1
    nodes=[];ids={}
    def node(p):
        key=(round(p[0],6),round(p[1],6))
        if key not in ids: ids[key]=len(nodes);nodes.append(p)
        return ids[key]
    els=[];sup=[]
    for i in range(n):
        a=2*np.pi*i/n; c=np.array([np.cos(a),np.sin(a)])*Rb_plus
        inward=a+np.pi
        off=np.pi/2-np.pi/n    # contact with neighbours, from the inward direction
        special=[0,off,2*np.pi-off] if glued else [0]
        th=[]
        s=sorted(special)+[2*np.pi]
        for u,v in zip(s,s[1:]):
            q=max(4,int(round(m*(v-u)/(2*np.pi))))
            th+=list(np.linspace(u,v,q,endpoint=False))
        idx=[node(c+np.array([np.cos(inward+t),np.sin(inward+t)])) for t in th] if glued else []
        if not glued:
            idx=[]
            for t in th:
                nodes.append(c+np.array([np.cos(inward+t),np.sin(inward+t)]));idx.append(len(nodes)-1)
        sup.append(idx[0])
        els+= [(idx[j],idx[(j+1)%len(idx)],i) for j in range(len(idx))]
    N=len(nodes);P=np.array(nodes);K=np.zeros((3*N,3*N));info=[]
    for a,b,i in els:
        d=P[b]-P[a];L=np.hypot(*d);cx,s=d/L
        EA=EA_ratio;EI=1
        k=np.array([[EA/L,0,0,-EA/L,0,0],[0,12/L**3,6/L**2,0,-12/L**3,6/L**2],[0,6/L**2,4/L,0,-6/L**2,2/L],
         [-EA/L,0,0,EA/L,0,0],[0,-12/L**3,-6/L**2,0,12/L**3,-6/L**2],[0,6/L**2,2/L,0,-6/L**2,4/L]])
        T=np.zeros((6,6));r=np.array([[cx,s,0],[-s,cx,0],[0,0,1]]);T[:3,:3]=r;T[3:,3:]=r
        dof=[3*a,3*a+1,3*a+2,3*b,3*b+1,3*b+2]
        K[np.ix_(dof,dof)]+=T.T@k@T;info.append((dof,k@T,L))
    fixed=[3*s+j for s in sup for j in range(3)]
    free=np.setdiff1d(np.arange(3*N),fixed)
    M=[]
    for ax in (0,1):
        f=np.zeros(3*N)
        for dof,_,L in info:
            f[dof[ax]]+=L/2/(2*np.pi);f[dof[3+ax]]+=L/2/(2*np.pi)
        u=np.zeros(3*N);u[free]=np.linalg.solve(K[np.ix_(free,free)],f[free])
        M.append(np.array([[ (kT@u[dof])[2],(kT@u[dof])[5]] for dof,kT,_ in info]).ravel())
    return np.hypot(*M).max()   # worst load direction
USED = {3: 0.338, 4: 0.242, 5: 0.190, 6: 0.180, 7: 0.178, 8: 0.178}

if __name__ == "__main__":
    exact = np.hypot(1.5 / (2 * np.pi), 0.5)
    single = k_of(6, False)
    print(f"one tube on its own: {single:.4f}, exact {exact:.4f}")
    assert abs(single / exact - 1) < 0.005
    for n, used in USED.items():
        k = k_of(n, m=96, EA_ratio=1e6)
        print(f"{n} touching tubes: {k:.4f}, used {used}")
        assert k <= used < 1.03 * k
