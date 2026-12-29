import net from 'node:net';
import fs from 'node:fs';
const port = Number(process.argv[2]);
net.createServer(socket => {
  let pending = Buffer.alloc(0);
  socket.on('error', () => {});
  socket.on('data', bytes => {
    pending = Buffer.concat([pending, bytes]);
    while (pending.length >= 4) {
      const length = pending.readInt32LE(0);
      if (length < 10 || length > 8192) { socket.destroy(); return; }
      if (pending.length < length + 4) break;
      const packet = pending.subarray(4, length + 4);
      pending = pending.subarray(length + 4);
      const id = packet.readInt32LE(0), kind = packet.readInt32LE(4);
      const reply = kind === 3 ? '' : fs.existsSync('/run/ark-test/players') ? '0. Alice, fixture-id\n' : 'No Players Connected';
      const body = Buffer.from(reply);
      const response = Buffer.alloc(body.length + 14);
      response.writeInt32LE(body.length + 10, 0); response.writeInt32LE(id, 4); response.writeInt32LE(kind === 3 ? 2 : 0, 8);
      body.copy(response, 12); socket.write(response);
    }
  });
}).listen(port, '127.0.0.1');
