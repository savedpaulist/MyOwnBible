"""Pack only public inference data. Run with the search experiment's Python."""
from pathlib import Path
import sys,struct,json,hashlib
import numpy as np
from safetensors import safe_open
root=Path(sys.argv[1])
exp=root/'experiment'
dest=Path(sys.argv[2])
mods=json.loads((exp/'modules.json').read_text())
assert len(mods)==14
with dest.open('wb') as out, safe_open(exp/'e5-int8.safetensors',framework='np') as weights:
    out.write(b'MOBE5V01')
    def block(b):
        out.write(struct.pack('<I',len(b)))
        out.write(b)
    block((root/'model/tokenizer.json').read_bytes())
    block(json.dumps(mods,ensure_ascii=False).encode())
    def tensor(key,shape,typ='<f2'):
        a=weights.get_tensor(key)
        assert a.shape==shape and a.dtype==typ,(key,a.shape,a.dtype)
        out.write(a.tobytes())
    def linear(key,rows,cols,bias=True):
        tensor(key+'.weight',(rows,cols),'i1')
        tensor(key+'.scale',(rows,1))
        if bias:tensor(key+'.bias',(rows,))
    def norm(key):
        for suffix in ('.weight','.bias'):tensor(key+suffix,(768,))
    for name,n in [('word',250002),('position',514),('token_type',1)]:
        linear('embeddings.'+name+'_embeddings',n,768,False)
    norm('embeddings.LayerNorm')
    for i in range(12):
        prefix='encoder.layer.'+str(i)+'.'
        for part in ('attention.self.query','attention.self.key','attention.self.value','attention.output.dense'):
            linear(prefix+part,768,768)
        norm(prefix+'attention.output.LayerNorm')
        linear(prefix+'intermediate.dense',3072,768)
        linear(prefix+'output.dense',768,3072)
        norm(prefix+'output.LayerNorm')
    a=np.load(exp/'addresses.npy')
    with np.load(exp/'passages8.npz') as idx:
        assert a.shape==(43802,14) and idx['codes'].shape==(43802,768)
        out.write(idx['codes'].astype('i1').tobytes())
        out.write(idx['scales'].astype('<f2').tobytes())
        out.write(a.astype('<u4').tobytes())
with dest.open('rb') as f:print(dest.stat().st_size,hashlib.file_digest(f,'sha256').hexdigest())
