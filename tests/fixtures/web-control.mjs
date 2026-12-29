import assert from 'node:assert/strict';
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
const origin = 'http://127.0.0.1:8080';
let seq = 0;
async function api(path, body, expected = 200) {
  const response = await fetch(origin + '/api/v1/' + path, body === undefined ? {} : { method: 'POST', headers: { Origin: origin, 'Content-Type': 'application/json', 'X-Ark-Control': '1' }, body: JSON.stringify(body) });
  const data = await response.json();
  assert.equal(response.status, expected, JSON.stringify(data)); return data;
}
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
async function complete(op, expected = 'succeeded') {
  for (let n = 0; n < 100; n++) {
    const current = await api('operations/' + op.id);
    if (['succeeded', 'failed', 'interrupted'].includes(current.state)) { assert.equal(current.state, expected, JSON.stringify(current)); assert(current.invocationId, 'worker invocation identity missing'); return current; }
    await wait(300);
  }
  throw Error('operation did not complete: ' + op.id);
}
async function submit(action, expected = 202) {
  // Retention tests deliberately advance the VM clock; wait for a new read
  // observation before requesting a confirmation. Mutations are never retried.
  for (let n = 0; n < 100; n++) {
    const status = await api('status');
    if (Math.abs(Math.floor(Date.now() / 1000) - status.observedEpoch) <= 15) break;
    await wait(200);
  }
  const preview = ['stop', 'restart', 'upgrade', 'restore'].includes(action.kind) ? await api('previews', { action }) : null;
  const body = { requestId: 'fixture-' + scenario + '-' + (++seq), action, previewId: preview?.id ?? null, confirmUnknownPlayers: true };
  const op = await api('operations', body, expected);
  return { op, body, preview };
}
const scenario = process.argv[2] || 'lifecycle';
if (scenario === 'zfs') {
  const list = await api('maps/astraeos/snapshots');
  assert(list.entries.some(s => s.name === 'old_world'));
  const { op } = await submit({ kind: 'restore', target: 'astraeos', snapshotName: 'old_world' });
  await complete(op);
  assert.equal(fs.readFileSync('/srv/ark/astraeos/world.ark', 'utf8').trim(), 'original');
  assert(!fs.existsSync('/srv/ark/astraeos/extra'));
  const after = await api('maps/astraeos/snapshots');
  assert(after.entries.some(s => s.name === 'new_world'));
  assert(after.entries.some(s => s.classification === 'safety'));
  assert.equal(execFileSync('systemctl', ['show', 'ark-astraeos', '-p', 'ActiveState', '--value'], { encoding: 'utf8' }).trim(), 'inactive');
  execFileSync('zfs', ['snapshot', 'tank/ark/astraeos@ephemeral']);
  const missingAction = { kind: 'restore', target: 'astraeos', snapshotName: 'ephemeral' };
  const missingPreview = await api('previews', { action: missingAction });
  execFileSync('zfs', ['destroy', 'tank/ark/astraeos@ephemeral']);
  await api('operations', { requestId: 'pruned-source', action: missingAction, previewId: missingPreview.id, confirmUnknownPlayers: true }, 404);
  fs.writeFileSync('/srv/ark/astraeos/world.ark', 'changed again\n');
  execFileSync('systemctl', ['start', 'ark-astraeos']);
  await complete((await submit({ kind: 'restore', target: 'astraeos', snapshotName: 'old_world' })).op);
  assert.equal(execFileSync('systemctl', ['show', 'ark-astraeos', '-p', 'ActiveState', '--value'], { encoding: 'utf8' }).trim(), 'active');
  assert.equal(fs.readFileSync('/srv/ark/astraeos/world.ark', 'utf8').trim(), 'original');
  execFileSync('systemctl', ['stop', 'ark-astraeos']);
} else if (scenario === 'zfs-failure') {
  const { op } = await submit({ kind: 'restore', target: 'astraeos', snapshotName: 'broken' });
  await complete(op, 'failed');
  assert(fs.existsSync('/var/lib/ark-snapshot-guards/astraeos/maintenance'));
  const response = await fetch(origin + '/api/v1/operations', { method: 'POST', headers: { Origin: origin, 'Content-Type': 'application/json', 'X-Ark-Control': '1' }, body: JSON.stringify({ requestId: 'guarded-start', action: { kind: 'start', target: 'astraeos' } }) });
  assert.equal(response.status, 409);
} else {
  const status = await api('status');
  assert.equal(status.maps.length, 3); assert(status.maps.every(m => m.readiness === 'ready' && m.players.count === 0));
  const logs = await api('maps/island/logs'); assert(!JSON.stringify(logs).includes('fixture-secret'));
  const foreign = await fetch(origin + '/api/v1/operations', { method: 'POST', headers: { Origin: 'http://foreign.test', 'Content-Type': 'application/json', 'X-Ark-Control': '1' }, body: '{}' }); assert.equal(foreign.status, 403);
  const missingConfirmation = await fetch(origin + '/api/v1/operations', { method: 'POST', headers: { Origin: origin, 'Content-Type': 'application/json', 'X-Ark-Control': '1' }, body: JSON.stringify({ requestId: 'without-confirmation', action: { kind: 'stop', target: 'island' } }) }); assert.equal(missingConfirmation.status, 400);
  const preview = await api('previews', { action: { kind: 'stop', target: 'island' } });
  fs.writeFileSync('/run/ark-test/players', 'one');
  await api('operations', { requestId: 'changed-count', action: { kind: 'stop', target: 'island' }, previewId: preview.id }, 409);
  fs.unlinkSync('/run/ark-test/players');
  const { op, body } = await submit({ kind: 'restart', target: 'island' });
  const same = await api('operations', body); assert.equal(same.id, op.id);
  await api('operations', { requestId: 'overlap', action: { kind: 'save', target: 'island' } }, 409);
  await complete(op);
  assert.equal((await api('requests/' + body.requestId)).id, op.id);
  for (const action of [{ kind: 'save', target: 'all' }, { kind: 'check_updates', target: 'installation' }, { kind: 'stop', target: 'all' }, { kind: 'start', target: 'all' }, { kind: 'restart', target: 'all' }, { kind: 'upgrade', target: 'installation' }]) {
    await complete((await submit(action)).op);
  }
  // Durable worker continues across broker/HTTP restarts; only fixture services are touched.
  const running = await submit({ kind: 'restart', target: 'island' });
  execFileSync('systemctl', ['restart', 'ark-control', 'ark-web']);
  await wait(1000); await complete(running.op);
  fs.writeFileSync('/run/ark-test/fail-stop', 'yes');
  await complete((await submit({ kind: 'stop', target: 'island' })).op, 'failed');
  fs.unlinkSync('/run/ark-test/fail-stop');
  await complete((await submit({ kind: 'start', target: 'island' })).op);
  fs.writeFileSync('/run/ark-test/fail-update', 'yes');
  await complete((await submit({ kind: 'upgrade', target: 'installation' })).op, 'failed');
  for (const map of ['island', 'astraeos', 'valguero']) {
    assert.equal(execFileSync('systemctl', ['show', 'ark-' + map, '-p', 'ActiveState', '--value'], { encoding: 'utf8' }).trim(), 'inactive');
  }
}
console.log('HTTP acceptance passed: ' + scenario);
