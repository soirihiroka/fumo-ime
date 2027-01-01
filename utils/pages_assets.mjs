/** Pages asset upload bridge for cf 1.0.0-beta.28.
 * Uses cf's credential resolver in memory; never logs or saves tokens.
 * Asset hashing follows Cloudflare's own hashFile (base64 + extension, BLAKE3).
 */
import {readFile, readdir, stat} from 'node:fs/promises';
import {createRequire} from 'node:module';
import path from 'node:path';
import {pathToFileURL} from 'node:url';

const [directory, cfRoot, project] = process.argv.slice(2);
if (!directory || !cfRoot || !/^[a-z0-9-]+$/.test(project)) throw new Error('Expected directory, cf package path, Pages project');
const require = createRequire(path.join(cfRoot, 'package.json'));
const {hash} = require('blake3-wasm');
const modules = await readdir(path.join(cfRoot, 'dist'));
const moduleFile = prefix => {
  const matches = modules.filter(n => n.startsWith(prefix) && n.endsWith('.mjs'));
  if (matches.length !== 1) throw new Error('Unsupported cf CLI version: credential adapter needs updating');
  return pathToFileURL(path.join(cfRoot, 'dist', matches[0])).href;
};
const authFile = moduleFile('auth-token-');
const authSource = await readFile(new URL(authFile), 'utf8');
const oauthFile = /from["']\.\/(oauth-[\w-]+\.mjs)["']/.exec(authSource)?.[1];
if (!oauthFile) throw new Error('Unsupported cf CLI authentication module');
const oauth = await import(pathToFileURL(path.join(cfRoot, 'dist', oauthFile)).href);
oauth.m(undefined, process.cwd());
const {t: getToken} = await import(authFile);
const token = await getToken();
const account = await oauth.a();
if (typeof token !== 'string' || !/^[0-9a-f]{32}$/.test(account)) throw new Error('Could not resolve cf authentication/account');

async function api(endpoint, credential, body) {
  for (let attempt = 0; attempt < 4; attempt++) {
    const response = await fetch('https://api.cloudflare.com/client/v4' + endpoint, {
      method: body === undefined ? 'GET' : 'POST',
      headers: {Authorization: `Bearer ${credential}`, 'Content-Type': 'application/json'},
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if ((response.status === 429 || response.status >= 500) && attempt < 3) {
      await new Promise(resolve => setTimeout(resolve, 1000 * 2 ** attempt)); continue;
    }
    let result;
    try { result = await response.json(); } catch { throw new Error(`Cloudflare API returned HTTP ${response.status}`); }
    if (!response.ok || result.success === false) {
      const messages = result.errors?.map(e => e.message).join('; ') || '';
      throw new Error(`Cloudflare API ${endpoint.split('/').slice(-2).join('/')} failed (${response.status}): ${messages}`);
    }
    return result.result;
  }
}
const {jwt} = await api(`/accounts/${account}/pages/projects/${project}/upload-token`, token);
const files = [];
async function walk(dir) {
  for (const entry of await readdir(dir, {withFileTypes: true})) {
    if (entry.name.startsWith('_') || entry.name.startsWith('.')) continue;
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) await walk(file);
    else if (entry.isFile()) {
      if ((await stat(file)).size > 25 * 1024 * 1024) throw new Error('Pages asset exceeds 25 MiB');
      const data = await readFile(file);
      const key = hash(data.toString('base64') + path.extname(file).slice(1)).toString('hex').slice(0, 32);
      const extension = path.extname(file);
      const type = ({'.html':'text/html; charset=utf-8','.svg':'image/svg+xml','.json':'application/json','.js':'text/javascript; charset=utf-8','.bin':'application/octet-stream'})[extension] || 'text/plain; charset=utf-8';
      files.push({file, key, type, pathname: '/' + path.relative(directory, file).split(path.sep).join('/')});
    }
  }
}
await walk(directory);
const missing = new Set(await api('/pages/assets/check-missing', jwt, {hashes: files.map(f => f.key)}));
let uploaded = 0;
for (const file of files) {
  if (!missing.has(file.key)) continue;
  await api('/pages/assets/upload', jwt, [{key:file.key,value:(await readFile(file.file)).toString('base64'),metadata:{contentType:file.type},base64:true}]);
  uploaded++;
  console.error(`Uploaded Pages asset ${uploaded}/${missing.size}: ${file.pathname}`);
}
await api('/pages/assets/upsert-hashes', jwt, {hashes: files.map(f => f.key)});
console.log(JSON.stringify(Object.fromEntries(files.map(f => [f.pathname, f.key]))));
