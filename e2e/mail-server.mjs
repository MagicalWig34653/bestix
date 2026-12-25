// A mail server that only keeps what it is given, and a reader for the little of MIME the checks need.
import { createServer } from 'node:net';

export function mailServer(port) {
  const received = [];
  const server = createServer((socket) => {
    let buffer = '';
    let data = null;
    socket.setEncoding('latin1');
    socket.on('error', () => {});
    socket.write('220 test\r\n');
    socket.on('data', (chunk) => {
      buffer += chunk;
      let end;
      while ((end = buffer.indexOf('\r\n')) >= 0) {
        const line = buffer.slice(0, end);
        buffer = buffer.slice(end + 2);
        if (data !== null) {
          if (line === '.') {
            received.push(read(data));
            data = null;
            socket.write('250 ok\r\n');
          } else data += `${line.startsWith('.') ? line.slice(1) : line}\r\n`;
        } else if (line.startsWith('DATA')) {
          data = '';
          socket.write('354 go\r\n');
        } else socket.write(line.startsWith('QUIT') ? '221 bye\r\n' : '250 ok\r\n');
      }
    });
  });
  server.listen(port, '127.0.0.1');
  server.unref();
  return {
    received,
    /** The first mail after `from` that matches. */
    async find(match, from = 0) {
      for (let i = 0; i < 150; i++) {
        const mail = received.slice(from).find(match);
        if (mail) return mail;
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      throw new Error('the mail did not arrive');
    },
  };
}

const utf8 = (bytes) => Buffer.from(bytes, 'latin1').toString('utf8');
const quoted = (text) => text.replace(/=\r\n/g, '').replace(/=([0-9A-F]{2})/g, (_, hex) => String.fromCharCode(parseInt(hex, 16)));
const word = (text) =>
  text.replace(/\?=\s+=\?/g, '?==?').replace(/=\?utf-8\?([bq])\?(.*?)\?=/gi, (_, kind, value) =>
    utf8(kind.toLowerCase() === 'b' ? Buffer.from(value, 'base64').toString('latin1') : quoted(value.replace(/_/g, ' '))),
  );

function read(raw) {
  const mail = { to: '', subject: '', text: '', html: '', files: [] };
  const walk = (part) => {
    const split = part.indexOf('\r\n\r\n');
    const head = part.slice(0, split).replace(/\r\n[ \t]+/g, ' ');
    let body = part.slice(split + 4);
    const header = (name) => head.match(new RegExp(`^${name}: (.*)$`, 'im'))?.[1] ?? '';
    mail.to ||= word(header('To'));
    mail.subject ||= word(header('Subject'));
    const type = header('Content-Type');
    const boundary = type.match(/boundary="?([^";]+)/)?.[1];
    if (boundary) return body.split(`--${boundary}`).slice(1, -1).forEach((p) => walk(p.replace(/^\r\n/, '')));
    const file = header('Content-Disposition').match(/filename="?([^";]+)/)?.[1];
    if (file) return mail.files.push(file);
    const encoding = header('Content-Transfer-Encoding').toLowerCase();
    if (encoding === 'base64') body = Buffer.from(body, 'base64').toString('latin1');
    if (encoding === 'quoted-printable') body = quoted(body);
    const content = utf8(body).replace(/\r\n/g, '\n');
    if (type.startsWith('text/html')) mail.html = content;
    else mail.text = content;
  };
  walk(raw);
  return mail;
}
