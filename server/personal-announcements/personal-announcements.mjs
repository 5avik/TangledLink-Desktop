import { randomBytes } from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';

const now = () => Math.floor(Date.now() / 1000);

export function openPersonalAnnouncements(path) {
  const db = new DatabaseSync(path);
  db.exec(`
    PRAGMA busy_timeout = 5000;
    CREATE TABLE IF NOT EXISTS personal_announcements (
      account TEXT NOT NULL, id TEXT NOT NULL, title TEXT NOT NULL,
      body TEXT NOT NULL, expires_at INTEGER NOT NULL,
      PRIMARY KEY (account, id)
    );
  `);
  const insert = db.prepare('INSERT INTO personal_announcements VALUES (?, ?, ?, ?, ?)');
  const prune = db.prepare('DELETE FROM personal_announcements WHERE expires_at <= ?');
  const list = db.prepare(`
    SELECT id, title, body, expires_at FROM personal_announcements
    WHERE account = ? AND expires_at > ? ORDER BY rowid DESC LIMIT 30
  `);
  return {
    feed(account) {
      return { announcements: list.all(account, now()) };
    },
    send(accounts, title, body, hours) {
      if (!accounts.length || !accounts.every(id => /^[A-Za-z0-9_-]{1,128}$/.test(id)))
        throw new Error('Specify valid VPN logins');
      if (!title.trim() || Array.from(title).length > 80 || !body.trim() || Array.from(body).length > 600)
        throw new Error('Title must be 1–80 characters and body 1–600 characters');
      if (!Number.isInteger(hours) || hours < 1 || hours > 720)
        throw new Error('Lifetime must be 1–720 hours');
      const sentAt = now();
      const id = randomBytes(16).toString('hex');
      db.exec('BEGIN IMMEDIATE');
      try {
        prune.run(sentAt);
        for (const account of new Set(accounts))
          insert.run(account, id, title, body, sentAt + hours * 3600);
        db.exec('COMMIT');
      } catch (error) {
        db.exec('ROLLBACK');
        throw error;
      }
      return id;
    },
    close() { db.close(); },
  };
}

export function personalAnnouncementsRoute(req, auth, store) {
  if (req.method !== 'GET' || req.url !== '/v1/announcements/personal') return null;
  const token = /^Bearer (\S+)$/.exec(req.headers.authorization ?? '')?.[1] ?? '';
  return store.feed(auth.session(token).account);
}
