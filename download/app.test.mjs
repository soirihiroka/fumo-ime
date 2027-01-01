import test from 'node:test';
import assert from 'node:assert/strict';
import {assembleApk, selectArtifact} from './app.js';
const hash = async bytes => Buffer.from(await crypto.subtle.digest('SHA-256', bytes)).toString('hex');
async function fixture() {
  const chunks = [new TextEncoder().encode('first'), new TextEncoder().encode('second'), new TextEncoder().encode('last')];
  const release = {size: 15, chunks: await Promise.all(chunks.map(async (data, i) => ({path:`/parts/1/00${i}.bin`,size:data.length,sha256:await hash(data)})))};
  const fetcher = async path => new Response(chunks[Number(path.match(/(\d+)\.bin/)[1])]);
  return {chunks, release, fetcher};
}
test('static parts produce the exact APK bytes and progress',async()=>{
 const {release,fetcher}=await fixture();const progress=[];
 const blob=await assembleApk(release,{fetcher,onProgress:n=>progress.push(n)});
 assert.equal(await blob.text(),'firstsecondlast');assert.equal(blob.type,'application/vnd.android.package-archive');assert.deepEqual(progress,[5,11,15]);
});
test('a corrupted part prevents creating an installable download',async()=>{
 const {release}=await fixture();await assert.rejects(assembleApk(release,{fetcher:async()=>new Response('wrong')}),/verification failed/);
});
test('truncated parts and HTTP errors do not silently complete',async()=>{
 const {release}=await fixture();await assert.rejects(assembleApk(release,{fetcher:async()=>new Response('x')}),/incomplete/);
 await assert.rejects(assembleApk(release,{fetcher:async()=>new Response('missing',{status:404})}),/404/);
});
test('cancellation stops the next part from downloading',async()=>{
 const {release,fetcher}=await fixture();const controller=new AbortController();let calls=0;
 await assert.rejects(assembleApk(release,{signal:controller.signal,fetcher:async p=>{calls++;return fetcher(p)},onProgress:()=>controller.abort()}),{name:'AbortError'});assert.equal(calls,1);
});
test('only same-site part paths can be fetched',async()=>{
 const {release,fetcher}=await fixture();release.chunks[0].path='https://elsewhere.invalid/file';await assert.rejects(assembleApk(release,{fetcher}),/Invalid download part/);
});
test('ARM64 is the default and each architecture selects its standalone installer',()=>{
 const artifacts=['arm64-v8a','x86_64'].map(abi=>({abi,abis:[abi],file:`fumo-keyboard-1.1.1-${abi}.apk`,sha256:'a'.repeat(64)}));
 const release={schemaVersion:2,artifacts};
 assert.equal(selectArtifact(release),artifacts[0]);assert.equal(selectArtifact(release,'x86_64'),artifacts[1]);
 assert.throws(()=>selectArtifact(release,'armeabi-v7a'),/Unsupported/);
 artifacts[1].abis=['arm64-v8a','x86_64'];assert.throws(()=>selectArtifact(release,'x86_64'),/unavailable/);
});
test('architecture-specific static parts reconstruct exact bytes',async()=>{
 const {release,fetcher}=await fixture();
 release.chunks.forEach(chunk=>chunk.path=chunk.path.replace('/1/','/1/arm64-v8a/'));
 assert.equal(await (await assembleApk(release,{fetcher})).text(),'firstsecondlast');
 release.chunks[0].path='/parts/1/../../other/000.bin';
 await assert.rejects(assembleApk(release,{fetcher}),/Invalid download part/);
});
test('legacy universal metadata remains readable without calling an ABI APK universal',()=>{
 const old={file:'fumo-keyboard-1.1.0.apk',sha256:'a'.repeat(64),abis:['arm64-v8a','x86_64']};
 assert.equal(selectArtifact(old,'x86_64'),old);
 assert.throws(()=>selectArtifact({...old,abis:['arm64-v8a']},'x86_64'),/unavailable/);
});
