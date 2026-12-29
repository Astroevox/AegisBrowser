# Server di sincronizzazione di Aegis

Un solo file PHP, senza database. Conserva i preferiti già cifrati dal browser: il server non può leggerli.

## Installazione
1. Serve PHP 7.4 o successivo a 64 bit, con HTTPS.
2. Scegli una chiave di registrazione di 16-128 caratteri (lettere, cifre, `-`, `_`).
3. Mettila in `AEGIS_SYNC_KEY` in cima a `index.php`, o nella variabile d'ambiente con lo stesso nome.
4. Carica `index.php` in una cartella pubblica, per esempio `https://esempio.it/sync/`.

I dati finiscono in `aegis-sync-data`, accanto alla cartella pubblica del sito. Con `AEGIS_SYNC_DATA` scegli un altro percorso. PHP deve poterci scrivere.

## In Aegis
Impostazioni → Sincronizzazione:
- indirizzo `https://esempio.it/sync/index.php#LA-TUA-CHIAVE` (la chiave serve solo a creare l'account);
- una frase segreta di almeno 10 caratteri, uguale su tutti i PC.

Si sincronizzano preferiti, cartelle e collegamenti della nuova scheda. Gli account sono al massimo 5 (`AEGIS_SYNC_MAX_ACCOUNTS`). Se perdi la frase, i dati non sono recuperabili.

## Limite dei tentativi
Dopo 20 accessi rifiutati (401 o 403) in 15 minuti, un IP riceve `429` con `Retry-After` fino alla scadenza, anche con il token giusto. Gli IPv6 contano per rete /64.

I contatori stanno in `attempts.php`, nella cartella dei dati: contengono solo l'hash dell'IP e si eliminano alla prima richiesta dopo la scadenza. Per sbloccare subito un IP basta cancellare quel file. I limiti sono `MAX_FAILURES` e `FAILURE_WINDOW` in `index.php`.

Dietro un reverse proxy PHP deve ricevere l'IP reale in `REMOTE_ADDR` (`mod_remoteip` su Apache, `real_ip` su nginx), altrimenti tutti i client condividono lo stesso limite.
