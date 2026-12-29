const { chromium } = require(process.env.PLAYWRIGHT_MODULE);
const assert = require('node:assert/strict');
const fs = require('node:fs');
const net = require('node:net');
const os = require('node:os');
const path = require('node:path');
const { spawn } = require('node:child_process');
(async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ark-browser-'));
  const socket = path.join(dir, 'control.sock');
  const operations = [], submitted = [], previews = [];
  let snapshots = [{ name: 'old_world', createdAt: '2026-12-27T12:00:00Z', classification: 'manual' }, { name: 'new_world', createdAt: '2026-12-28T12:00:00Z', classification: 'daily' }];
  let offline = false;
  const maps = ['astraeos', 'island', 'valguero'].map(id => ({ id, title: id === 'island' ? 'The Island' : id === 'astraeos' ? 'Astraeos' : 'Valguero', serviceState: 'active', readiness: 'ready', players: { count: null }, statusText: 'Live: advertising for join', guarded: false, guardReason: null }));
  function response(request) {
    if (offline) return { status: 503, data: { code: 'unavailable', message: 'fixture offline' } };
    switch (request.method) {
      case 'status': return { status: 200, data: { maps, update: { installedBuild: '100', availableBuild: '101', checkedAt: null, error: '' }, observedAt: new Date().toISOString(), observedEpoch: Math.floor(Date.now() / 1000), activeOperations: [], recentOperations: operations } };
      case 'logs': return { status: 200, data: { lines: ['ServerAdminPassword=[redacted]', 'Fixture is ready'] } };
      case 'snapshots': return { status: 200, data: { entries: snapshots, nextCursor: null, policy: 'Keep 60 frequent / 48 hourly / 30 daily / 12 monthly' } };
      case 'preview': {
        const preview = { id: 'preview-' + previews.length, affectedMaps: [request.action.target], playerObservations: maps.filter(m => m.id === request.action.target || request.action.target === 'installation' || request.action.target === 'all'), expiresAt: new Date(Date.now() + 30000).toISOString(), unknownPlayers: true };
        previews.push(preview); return { status: 200, data: preview };
      }
      case 'submit': {
        submitted.push(request.submission);
        const op = { id: 'job-' + submitted.length, action: request.submission.action, state: 'succeeded', stage: 'Complete', error: null, acceptedAt: new Date().toISOString() };
        operations.unshift(op); return { status: 202, data: op };
      }
      case 'lookup': return { status: 200, data: operations[0] };
      default: return { status: 404, data: { code: 'unknown' } };
    }
  }
  const broker = net.createServer(stream => {
    let data = Buffer.alloc(0);
    stream.on('error', () => {});
    stream.on('data', bytes => {
      data = Buffer.concat([data, bytes]);
      if (data.length < 4 || data.length < data.readUInt32BE() + 4) return;
      const request = JSON.parse(data.subarray(4).toString());
      assert.equal(request.version, 1);
      const body = Buffer.from(JSON.stringify(response(request.request)));
      const length = Buffer.alloc(4); length.writeUInt32BE(body.length);
      stream.end(Buffer.concat([length, body]));
    });
  });
  await new Promise(resolve => broker.listen(socket, resolve));
  const web = spawn(process.env.ARK_WEB_BIN, { env: { ...process.env, ARK_CONTROL_SOCKET: socket, ARK_WEB_ASSETS: process.env.ARK_WEB_ASSETS, ARK_WEB_LISTEN: '127.0.0.1:18080', ARK_WEB_ORIGINS: 'http://127.0.0.1:18080' }, stdio: 'inherit' });
  let browser;
  try {
    for (let n = 0; n < 100; n++) { try { if ((await fetch('http://127.0.0.1:18080/')).ok) break; } catch {} await new Promise(resolve => setTimeout(resolve, 100)); }
    browser = await chromium.launch({ headless: true, executablePath: process.env.CHROMIUM_BIN, args: ['--no-sandbox'] });
    const page = await browser.newPage({ viewport: { width: 1360, height: 1000 } });
    const errors = []; page.on('pageerror', e => errors.push(e.message));
    await page.goto('http://127.0.0.1:18080/');
    await page.getByText('Connected · LAN', { exact: true }).waitFor();
    assert.equal(await page.locator('.map-card').count(), 3);
    await page.locator('.map-card').filter({ hasText: 'The Island' }).click();
    await page.getByRole('button', { name: 'Stop', exact: true }).click();
    await page.getByRole('dialog').waitFor();
    await page.getByText('I understand that some player counts are unknown.').waitFor();
    assert(await page.getByRole('button', { name: 'Confirm operation' }).isDisabled());
    await page.waitForFunction(() => document.getElementById("confirmation")?.contains(document.activeElement));
    await page.keyboard.press('Escape');
    await page.getByRole("dialog").waitFor({ state: "detached" });
    assert.equal(await page.getByRole('dialog').count(), 0); assert.equal(submitted.length, 0);
    await page.getByRole('button', { name: 'Stop', exact: true }).click();
    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    await page.getByRole("dialog").waitFor({ state: "detached" });
    assert.equal(submitted.length, 0);
    for (const label of ['Start', 'Save world', 'Check for updates', 'Start all', 'Save all']) {
      const before = submitted.length;
      await page.getByRole('button', { name: label, exact: true }).click();
      await page.waitForFunction(count => document.querySelector('.notice')?.textContent.includes('Accepted:'), before);
      await page.waitForTimeout(100);
      assert.equal(submitted.length, before + 1);
    }
    for (const label of ['Stop', 'Restart', 'Stop all', 'Restart all', 'Upgrade all…']) {
      const before = submitted.length;
      await page.getByRole('button', { name: label, exact: true }).click();
      await page.getByRole('checkbox').check();
      await page.getByRole('button', { name: 'Confirm operation' }).click();
      await page.waitForFunction(() => !document.getElementById('confirmation'));
      assert.equal(submitted.length, before + 1);
      assert.equal(submitted.at(-1).confirmUnknownPlayers, true);
    }
    await page.locator('.snapshot').filter({ hasText: 'old_world' }).click();
    snapshots.reverse();
    await page.getByRole('button', { name: 'Refresh snapshots' }).click();
    await page.waitForTimeout(100);
    assert(await page.locator('.snapshot').filter({ hasText: 'old_world' }).getByRole('radio').isChecked());
    await page.getByRole('button', { name: 'Restore selected…' }).click();
    await page.getByText(/Shared settings and cluster data are outside this restore/).waitFor();
    await page.getByRole('checkbox').check();
    await page.getByRole('button', { name: 'Confirm operation' }).click();
    await page.waitForFunction(() => !document.getElementById('confirmation'));
    assert.equal(submitted.at(-1).action.snapshotName, 'old_world');
    await page.evaluate(() => localStorage.setItem('ark-control-pending-request', 'previous-intent'));
    await page.reload(); await page.getByText(/Recovered operation:/).waitFor();
    await page.screenshot({ path: path.join(process.env.ARTIFACTS || dir, 'ark-desktop.png'), fullPage: true });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.screenshot({ path: path.join(process.env.ARTIFACTS || dir, 'ark-mobile.png'), fullPage: true });
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    offline = true;
    await page.getByText('Observations stale', { exact: true }).waitFor({ timeout: 12000 });
    assert(await page.getByRole('button', { name: 'Start', exact: true }).isDisabled());
    assert.deepEqual(errors, []);
    console.log('Browser acceptance passed: controls, unknown-player confirmation, cancellation, snapshots, reload, mobile, stale state');
  } finally {
    if (browser) await browser.close();
    web.kill(); broker.close(); fs.rmSync(dir, { recursive: true, force: true });
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
