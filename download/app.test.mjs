import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';

const read = path => readFileSync(new URL(path, import.meta.url), 'utf8');
const html = read('./site/index.html');
const latest = 'https://github.com/soirihiroka/fumo-ime/releases/latest';

test('both native downloads use the published GitHub asset names', () => {
  const links = [...html.matchAll(/href="([^"]+\.apk)"/g)].map(match => match[1]);
  assert.deepEqual(links, ['arm64-v8a', 'x86_64'].map(abi =>
    latest + '/download/fumo-keyboard-' + abi + '.apk'));
  assert.ok(read('../.github/workflows/android.yml').includes('dist/signed/fumo-keyboard-$abi.apk'));
  assert.doesNotMatch(html, /<script|\/parts\/|\{\{/);
});

test('the page links to checksums, release notes and the pinned certificate', () => {
  assert.ok(html.includes('href="' + latest + '/download/SHA256SUMS"'));
  assert.ok(html.includes('href="' + latest + '"'));
  const [, digest] = read('../utils/ci_release.py').match(/CERTIFICATE = "([a-f0-9]{64})"/);
  assert.ok(html.includes(digest));
});
