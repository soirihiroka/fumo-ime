// All download work happens in the browser. The server only serves static files.
export function selectArtifact(release, abi = 'arm64-v8a') {
  if (!['arm64-v8a', 'x86_64'].includes(abi)) throw new Error('Unsupported architecture');
  const artifact = release.schemaVersion === 2
    ? release.artifacts?.find(item => item.abi === abi && item.abis?.length === 1 && item.abis[0] === abi)
    : release.abis?.includes(abi) ? release : undefined;
  if (!artifact || !/^fumo-keyboard-[\w.\-]+\.apk$/.test(artifact.file) || !/^[0-9a-f]{64}$/.test(artifact.sha256)) throw new Error('Installer unavailable for this architecture');
  return artifact;
}
export async function assembleApk(release, {fetcher = fetch, signal, onProgress = () => {}} = {}) {
  if (!Number.isSafeInteger(release.size) || release.size <= 0 || !Array.isArray(release.chunks) || !release.chunks.length) throw new Error('Invalid release metadata');
  const parts = [];
  let received = 0;
  for (const chunk of release.chunks) {
    if (!/^\/parts\/\d+\/(?:(?:arm64-v8a|x86_64|universal)\/)?\d{3}\.bin$/.test(chunk.path) || !/^[0-9a-f]{64}$/.test(chunk.sha256)) throw new Error('Invalid download part');
    signal?.throwIfAborted();
    const response = await fetcher(chunk.path, {signal});
    if (!response.ok) throw new Error(`Download failed (${response.status}). Please try again.`);
    const blob = await response.blob();
    if (blob.size !== chunk.size) throw new Error('A download part was incomplete. Please try again.');
    // Verify one small part at a time rather than copying the entire APK into JS memory.
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', await blob.arrayBuffer()));
    const hex = Array.from(digest, byte => byte.toString(16).padStart(2, '0')).join('');
    if (hex !== chunk.sha256) throw new Error('Download verification failed. Please try again.');
    signal?.throwIfAborted();
    parts.push(blob);
    received += blob.size;
    onProgress(received, release.size);
  }
  if (received !== release.size) throw new Error('The download size did not match the release.');
  return new Blob(parts, {type: 'application/vnd.android.package-archive'});
}

if (typeof document !== 'undefined') {
  const button = document.getElementById('download-button');
  const label = document.getElementById('download-label');
  const status = document.getElementById('download-status');
  const progress = document.getElementById('progress');
  const progressBox = document.getElementById('download-progress');
  const cancel = document.getElementById('cancel-download');
  const architecture = document.getElementById('architecture');
  const size = document.getElementById('download-size');
  const checksum = document.getElementById('apk-sha');
  let controller, readyUrl, filename;
  let metadata;
  function updateSelection() {
    if (readyUrl) URL.revokeObjectURL(readyUrl);
    readyUrl = undefined;
    label.textContent = 'Download APK';
    status.textContent = '';
    if (metadata) {
      const artifact = selectArtifact(metadata, architecture.value);
      size.textContent = `${(artifact.size / 1024 ** 2).toFixed(1)} MiB`;
      checksum.textContent = artifact.sha256;
    }
  }
  architecture.addEventListener('change', updateSelection);
  function save() {
    const link = document.createElement('a');
    link.href = readyUrl;
    link.download = filename;
    document.body.append(link);
    link.click();
    link.remove();
  }
  cancel.addEventListener('click', () => controller?.abort());
  fetch('/release.json', {cache: 'no-cache'}).then(async response => {
    if (!response.ok) throw new Error('Release information is unavailable. Tap Download to retry.');
    metadata = await response.json();
    updateSelection();
  }).catch(error => { status.textContent = error.message; }).finally(() => { button.disabled = false; });
  button.addEventListener('click', async () => {
    if (readyUrl) { save(); return; }
    button.disabled = true;
    architecture.disabled = true;
    button.setAttribute('aria-busy', 'true');
    controller = new AbortController();
    label.textContent = 'Downloading…';
    progressBox.hidden = false;
    progress.value = 0;
    status.textContent = 'Keep this tab open.';
    try {
      const response = await fetch('/release.json', {cache: 'no-cache', signal: controller.signal});
      if (!response.ok) throw new Error('Release information is unavailable. Please try again.');
      metadata = await response.json();
      const release = selectArtifact(metadata, architecture.value);
      size.textContent = `${(release.size / 1024 ** 2).toFixed(1)} MiB`;
      checksum.textContent = release.sha256;
      filename = release.file;
      const blob = await assembleApk(release, {signal: controller.signal, onProgress(received, total) {
        progress.value = received / total * 100;
        label.textContent = `Downloading ${Math.round(progress.value)}%`;
      }});
      readyUrl = URL.createObjectURL(blob);
      label.textContent = 'Download again';
      status.textContent = 'APK verified. If the download didn’t start, tap again.';
      save();
    } catch (error) {
      label.textContent = 'Download APK';
      status.textContent = error.name === 'AbortError' ? 'Download cancelled.' : error.message;
    } finally {
      button.disabled = false;
      architecture.disabled = false;
      button.setAttribute('aria-busy', 'false');
      progressBox.hidden = true;
      controller = undefined;
    }
  });
}
