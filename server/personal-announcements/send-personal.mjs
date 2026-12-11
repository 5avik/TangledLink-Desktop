import { openPersonalAnnouncements } from './personal-announcements.mjs';

const [recipients, hours, title, body] = process.argv.slice(2);
if (!recipients || !hours || !title || !body) {
  console.error('Usage: node send-personal.mjs LOGIN[,LOGIN...] HOURS TITLE BODY');
  process.exit(1);
}
process.umask(0o077);
const store = openPersonalAnnouncements(
  process.env.PERSONAL_ANNOUNCEMENTS_DB ?? '/var/lib/tngl-auth/personal-announcements.sqlite',
);
try {
  console.log(store.send(recipients.split(',').map(login => login.trim()), title, body, Number(hours)));
} finally {
  store.close();
}
