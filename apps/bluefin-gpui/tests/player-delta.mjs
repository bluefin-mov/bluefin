// Exercise both sides of the update format without a network or browser.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { applyUpdate } from '../site/startup.js'

const dir = mkdtempSync(join(tmpdir(),'bluefin-update-test-'))
try {
  const [tool,from,to] = ['delta','base','target'].map(name => join(dir,name))
  execFileSync('rustc',['--edition=2024','-O',fileURLToPath(new URL('../site/delta.rs',import.meta.url)),'-o',tool])
  function check(a,b) {
    writeFileSync(from,a)
    writeFileSync(to,b)
    const patch = execFileSync(tool,[from,to])
    const original = Buffer.from(a)
    assert.deepEqual(Buffer.from(applyUpdate(a,patch,b.length)),b)
    assert.deepEqual(a,original)
    assert.throws(() => applyUpdate(a,patch.subarray(0,-1),b.length))
    assert.throws(() => applyUpdate(a,Buffer.concat([patch,Buffer.of(1)]),b.length))
  }
  check(Buffer.alloc(0),Buffer.from('new'))
  check(Buffer.from('old'),Buffer.alloc(0))
  const a = Buffer.alloc(64000)
  for (let i=0;i<a.length;i++) a[i]=(i*17 ^ (i>>3))&255
  const b = Buffer.from(a)
  for (let i=80;i<60000;i+=48) {
    a.set([16,139,1,16,241,179,2],i)
    b.set([16,177,1,16,199,192,2],i)
  }
  check(a,a)
  check(a,b)
  check(a,Buffer.concat([b.subarray(0,700),Buffer.from('insert here'),b.subarray(701,5000),b.subarray(5020)]))
  assert.throws(() => applyUpdate(a,Buffer.alloc(12),1))
  console.log('Exact player reconstruction and malformed patch rejection passed')
} finally { rmSync(dir,{recursive:true,force:true}) }
