// Firma Ed25519 dei pacchetti di aggiornamento.
//   node installer/sign.cjs keygen
//   node installer/sign.cjs sign <file> <versione>
//   node installer/sign.cjs verify <file> <versione>
// La chiave privata resta in ~/.aegis-release, fuori dal repository.
const crypto = require('node:crypto')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { execFileSync } = require('node:child_process')

const KEY = path.join(os.homedir(), '.aegis-release', 'update-key.pk8')
const SOURCE = path.join(__dirname, '../crates/aegis-desktop/src/update.rs')
// Intestazione DER di una chiave pubblica Ed25519: seguono i 32 byte grezzi.
const SPKI = Buffer.from('302a300506032b6570032100', 'hex')

const rawPublic = (key) =>
  crypto
    .createPublicKey(key)
    .export({ type: 'spki', format: 'der' })
    .subarray(SPKI.length)
    .toString('base64')

// La chiave che conta è quella compilata nel browser.
function trustedKey() {
  const found = fs
    .readFileSync(SOURCE, 'utf8')
    .match(/const UPDATE_KEY: &str = "([A-Za-z0-9+/]{43}=)"/)
  if (!found) throw Error('UPDATE_KEY non trovata in update.rs')
  return found[1]
}

// Deve produrre gli stessi byte di signed_message in update.rs.
function message(file, version) {
  const number = /^v?((?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2})$/.exec(version)
  if (!number) throw Error('Versione non valida: ' + version)
  const hash = crypto.createHash('sha256').update(fs.readFileSync(file))
  return Buffer.from(
    `aegis-update-v1\n${path.basename(file)}\n${number[1]}\n${hash.digest('hex')}\n`,
  )
}

function verify(data, signature) {
  const der = Buffer.concat([SPKI, Buffer.from(trustedKey(), 'base64')])
  const key = crypto.createPublicKey({ key: der, type: 'spki', format: 'der' })
  return crypto.verify(null, data, key, signature)
}

function keygen() {
  fs.mkdirSync(path.dirname(KEY), { recursive: true, mode: 0o700 })
  const { privateKey } = crypto.generateKeyPairSync('ed25519')
  // «wx» rifiuta di sovrascrivere: perdere la chiave blocca gli aggiornamenti.
  fs.writeFileSync(KEY, '', { flag: 'wx', mode: 0o600 })
  if (process.platform === 'win32')
    execFileSync('icacls', [
      KEY,
      '/inheritance:r',
      '/grant:r',
      os.userInfo().username + ':F',
    ])
  fs.writeFileSync(KEY, privateKey.export({ type: 'pkcs8', format: 'der' }))
  console.log('Chiave privata: ' + KEY)
  console.log('Chiave pubblica: ' + rawPublic(privateKey))
}

function sign(file, version) {
  if (!fs.existsSync(KEY)) throw Error('Chiave privata assente: ' + KEY)
  const key = crypto.createPrivateKey({
    key: fs.readFileSync(KEY),
    type: 'pkcs8',
    format: 'der',
  })
  const data = message(file, version)
  const signature = crypto.sign(null, data, key)
  if (!verify(data, signature))
    throw Error('La chiave privata non corrisponde a UPDATE_KEY in update.rs')
  fs.writeFileSync(file + '.sig', signature.toString('base64') + '\n')
  console.log('Firmato ' + file + '.sig')
}

function check(file, version) {
  const text = fs.readFileSync(file + '.sig', 'utf8').trim()
  if (!verify(message(file, version), Buffer.from(text, 'base64')))
    throw Error('Firma non valida: ' + file)
  console.log('Firma valida: ' + file)
}

try {
  const [command, file, version, ...rest] = process.argv.slice(2)
  if (command === 'keygen' && !file) keygen()
  else if (command === 'sign' && version && !rest.length) sign(file, version)
  else if (command === 'verify' && version && !rest.length) check(file, version)
  else
    throw Error(
      'Uso: sign.cjs keygen | sign <file> <versione> | verify <file> <versione>',
    )
} catch (error) {
  console.error(error.message)
  process.exitCode = 1
}
