# AegisBrowser

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/logo-black.svg">
  <img src="docs/logo-white.svg" alt="Logo di AegisBrowser" width="64">
</picture>

`main.rs` avvia il programma, `app.rs` tiene stato ed eventi, `commands.rs` i comandi tipizzati della barra, `page.rs` le viste. `popup.rs`, `blocker.rs`, `update.rs` e `session_mode.rs` contengono le funzioni omonime. La diagnostica (`qa.rs`) è compilata solo con la feature `qa`. Ogni finestra aggiuntiva è un processo separato sullo stesso profilo WebView2.

Il passaggio a schermo intero parte dall’evento ContainsFullScreenElementChanged del controllo WebView2 della scheda attiva. La finestra Tao usa il monitor corrente e conserva il posizionamento precedente. La WebView della barra viene nascosta e la pagina occupa l’intera area client. La modalità F11 e quella del documento sono distinte.

Risparmio memoria usa TrySuspend e Resume per le pagine inattive, dopo aver controllato scheda corrente, stato del lettore, visibilità del controllo nativo e presenza di audio. Il profilo della barra usa MemoryUsageTargetLevel, senza sospendere i timer. Gli esiti asincroni di sospensione vengono confrontati con la scheda attiva prima di applicarli. Il rilascio manuale elimina la WebView della sola scheda selezionata e cambia ID per evitare che eventi tardivi del documento precedente la modifichino.

## Linux e macOS

`crates/aegis-lite` è un secondo programma sul motore WebKit di sistema. Non copia l’interfaccia: include con `#[path]` i moduli portabili di aegis-desktop (indirizzi, disposizione, pagina della barra, blocco, preferiti, password, lettura, sincronizzazione, aggiornamenti, traduzione locale, stili e strumenti delle pagine) e gli stessi file HTML, CSS e JavaScript. `lite.css` e `lite.js` nascondono le funzioni assenti. `platform.rs` contiene le sole parti diverse: su Linux le viste stanno in un `gtk::Fixed`, su macOS sono figlie della finestra. `rules.rs` traduce le liste nel formato dei content blocker di WebKit, che le compila in secondo piano e le applica dentro il motore. `runtime.rs` cifra i segreti con AES-256-GCM e una chiave in un file leggibile solo dall’utente. Su Windows il programma si compila solo per provare il guscio comune, senza blocco.

Differenze di piattaforma in `platform.rs`: su Linux WebKitGTK scarica da sé solo gli allegati, quindi `decide-policy` scarica ogni risposta che non sa mostrare; i download si seguono e si annullano con gli oggetti `WebKitDownload`; la modalità leggera spegne l'accelerazione grafica delle viste; le anteprime delle schede sono istantanee cairo in PNG. Su macOS il download appartiene a wry: l'avanzamento si legge dalla dimensione del file e non si può annullare; le anteprime usano `takeSnapshot`. Con Wayland tao non conosce la posizione del puntatore, perciò il link trascinato sul bordo non apre una finestra. `crates/aegis-lite/smoke.js` prova queste funzioni nella CI su entrambi i sistemi.

Su Linux lo stesso binario esce come `.deb` (`packaging/linux.sh`) e come AppImage (`packaging/appimage.sh`, appimagetool e runtime a versione fissa). L'AppImage usa il WebKitGTK del sistema. `update.rs` sceglie il pacchetto con la variabile `APPIMAGE`, impostata dal runtime: il `.deb` passa da `pkexec dpkg`, l'AppImage viene ricopiata e verificata accanto al file in uso e poi rinominata al suo posto, senza permessi di amministratore.

`smoke.js` è la prova guidata della CI (`unix.yml`), attiva solo con la feature `qa`: parte quando la barra è pronta, controlla blocco, schede, menu e impostazioni e salva le schermate.

## Interfaccia a margini

La WebView della barra copre tutta la finestra; le pagine stanno sopra, rientrate dei margini che `studio.js` comunica con `layoutChange` (colonna delle schede, barra dei preferiti, pannello laterale). Lo schermo diviso mostra due viste. Il pannello laterale è una vista con numero riservato (`studio::SIDE`), mai una scheda. Quando la barra apre un dialogo, `cover` nasconde le pagine. `studio.rs` contiene i comandi di queste funzioni, `bookmarks.rs` l'importazione, `speak.js` la lettura vocale, `sync.rs` la cifratura e lo scambio con `server/sync/index.php`.

`productivity.js` contiene le impostazioni per sito, gli spazi di lavoro e la palette dei comandi (`Ctrl+K`), uguali sui tre sistemi. Zoom e audio restano nella barra: lo zoom si applica a fine caricamento, l'audio con `site_mute.js`, che copre anche i video aggiunti dopo e quelli creati con `new Audio()`. JavaScript e immagini li applica il motore, che riceve solo gli host con `sitePrefs` (`lists::SitePrefs`, vale anche per i sottodomini). Su Windows `script_policy` cambia `IsScriptEnabled` in `NavigationStarting` e il filtro delle richieste blocca le immagini del sito; dopo il cambio la pagina si ricarica senza cache con `Page.reload`, perché le immagini già in memoria non passano dal filtro. Su Linux `load-changed` cambia `enable-javascript-markup` prima che arrivi il documento; su macOS il wry incluso implementa `decidePolicyForNavigationAction:preferences:` e imposta `allowsContentJavaScript`. Con WebKit le immagini si bloccano con una regola `resource-type: image` in coda alle liste, valida anche a blocco spento. Gli script della vista restano sempre permessi. Gli spazi salvano le schede nel formato della sessione e le riaprono in pausa, senza caricarle. Il pannello laterale riceve le password come una scheda: `passwords::Host` conosce la vista `SIDE`.

## Profili, DNS cifrato e rapporti di arresto (Windows)

`profiles.rs` gestisce i profili separati. Il predefinito resta in `%LOCALAPPDATA%/AegisBrowser`, gli altri stanno in `Profiles/<id>` con la stessa struttura: cookie, preferiti, estensioni, password e sincronizzazione sono quindi distinti. `--profile=<id>` accetta solo `[a-z0-9-]`, un valore dubbio ferma l'avvio. L'eliminazione rinomina la cartella prima di cancellarla, cosa che riesce solo a profilo chiuso. `Updates/windows.lock` è comune: il setup aspetta le finestre di tutti i profili.

`engine.rs` fa fissare le opzioni del motore alla prima finestra di un profilo (`engine.lock`, `engine-active`); le altre le copiano, perché WebView2 rifiuta viste con opzioni diverse. `doh.rs` imposta il DNS cifrato. WebView2 ignora gli argomenti `--dns-over-https-*`, quindi si scrive la voce `dns_over_https` in `EBWebView/Local State`, solo a motore spento (`lockfile`). Con un server scelto non c'è ritorno al DNS in chiaro. Riguarda le pagine: aggiornamenti, liste e sincronizzazione usano il DNS di sistema.

`crash.rs` scrive in `crash/` un file per ogni panic e, al massimo tre volte per sessione, per i processi del motore caduti (ProcessFailed). Ne restano dieci, non vengono inviati e al riavvio compare un avviso. `node installer/features-e2e.cjs dns|crash|profiles` prova le tre funzioni con dati temporanei.

## Applicazione distribuita su Windows

Il pacchetto creato da setup.iss installa il binario aegis-desktop con il nome aegis-browser.exe.

Il logo è il segno `logo` di `icons.js`. Quello ufficiale è bianco su sfondo trasparente (`docs/logo-white.svg`/`.png`); la variante nera (`docs/logo-black.*`) serve sugli sfondi chiari. `node installer/branding.cjs` ricava dallo stesso disegno `installer/aegis.ico`, `installer/badge.bmp`, `installer/panel.bmp`, `crates/aegis-lite/packaging/aegis.png` e le due varianti.

| Componente | Responsabilità | Verifica |
| --- | --- | --- |
| aegis-desktop/src/main.rs | Finestra Tao, comandi JSON della barra, registro delle WebView Wry, navigazione HTTPS, eventi e ridimensionamento | Test Rust e diagnostica WebView2 |
| shell.html, app.js, tabs.js | Interfaccia locale, input, identificatori delle schede, destinazione richiesta e caricamento | check-shell.ps1 e layout.cjs |
| library.js e session.js | Preferiti, cronologia in memoria, ripristino delle schede alla riapertura e recupero dopo la chiusura | recovery.cjs e prova HTTPS |
| extensions.rs e styles/*.css | Generazione e verifica dei sedici pacchetti Manifest V3 inclusi, limitati al documento principale HTTPS. I selettori sono attivati da una maschera a sedici bit. | Test Rust, extensions.cjs e check-shell.ps1 -Release -Online |
| menu.js, panel.js, native_panel.rs | Menu HTML nelle schermate locali e WebView temporanea sopra le pagine web. Un token associa la risposta al menu attivo | Test Rust del modello e prova HTTPS |
| extras.js, panel.js, aegis-extension-host/src/web.rs | L’icona mostra l’avanzamento dei download e apre gli ultimi cinque file. La cronologia esclude i trasferimenti in corso e le finestre private | `node installer/download-e2e.cjs` con build `qa`, anche con `--private` e `--cancel` |
| parallel.rs, downloads.rs, aegis-extension-host/src/web.rs, sparse.rs | Su Windows ogni download http e https resta in attesa (deferral di WebView2) mentre Aegis chiede al server il primo byte con `Range`, con cookie, agente e pagina di provenienza della scheda. Con 206 e la stessa dimensione vista dal motore, il file da 2 MB in su si scarica in parti parallele (8 connessioni, da 1 a 32 nelle impostazioni); chi finisce prende metà della parte più lunga. Senza Range, con compressione, con un ETag che cambia o con un server lento il download torna al motore con una connessione. Il file parziale è sparso, a fine download riceve Zone.Identifier. I cookie non seguono un reindirizzamento verso un altro sito | `cargo test -p aegis-desktop parallel` e `node installer/parallel-e2e.cjs` con build `qa` |
| update.rs, update_install.rs, setup.iss | Il banner invia solo la versione. Rust seleziona il pacchetto ufficiale, ne verifica dimensione e SHA-256 e avvia l’installazione. Su Windows il setup aspetta la chiusura del processo e riapre Aegis | `node installer/update-downloads.cjs` e `installer/check-auto-update.ps1` |
| WebView2 | Rendering dei siti, JavaScript delle pagine, rete, cache, cookie e profilo | Prova di navigazione su example.org |
| tools.js, page_context.js | Puntine indipendenti dall’attivazione, menu pagina, lingua di destinazione e conferma per Google Traduttore | tools.cjs e check-shell.ps1 -Release -Translation |
| translation.rs, page_text.js, local_engine.js | Estrazione e ripristino dei nodi del documento, risorse locali e worker Bergamot | Test Rust, check-engine.cjs e check-shell.ps1 -Release -Translation |

Il motore locale si avvia alla prima traduzione. Le sei risorse in lang sono incorporate nel binario e servite dal protocollo locale dell’interfaccia. Ogni richiesta ha un identificatore e una scheda. I risultati si applicano ai nodi ancora connessi che contengono il testo atteso. I cambi di pagina invalidano il lavoro in corso. L’opzione Google, separata, apre un URL in una nuova scheda dopo la conferma dell’utente.

### Lettura DSA

reader.js salva i sette indici delle preferenze e la scelta automatica. Ogni scheda può avere una sola eccezione temporanea. Al termine del caricamento della pagina, la barra applica la configurazione effettiva attraverso il comando reading. reader.rs controlla numero, tipo e limiti degli indici. reader_style.js applica lo stesso foglio di stile costruito in memoria al documento oppure alla radice isolata dell’anteprima. La disattivazione rimuove il foglio e il carattere aggiunti da Aegis senza ripristinare copie del testo. Il file originale di OpenDyslexic viene incorporato nel programma e inviato alla pagina solo quando viene scelto questo carattere.

### Sessioni e strumenti

imports.rs indicizza i file di sessione nei profili Windows. Un indice della lista seleziona il file da leggere in un thread separato. Il parser Chromium ricostruisce le schede del registro SNSS. Firefox usa decompressione LZ4 con limite e deserializzazione dei soli campi utili. transfer.js gestisce selezione, copie nel profilo e riapertura progressiva. Le pagine web non hanno accesso a questi comandi.

actions.js e utilities.rs gestiscono gli strumenti richiesti dall’utente. Il codice QR è calcolato localmente. store.rs verifica l’origine, il percorso e l’identificativo della scheda del Chrome Web Store confrontandola con l’indirizzo della WebView attiva. Il collegamento a Chrome passa solo la pagina ufficiale, senza query e frammento. Il messaggio “Download interrupted” compariva dopo un clic lasciato al gestore dello Store. Nella pagina di dettaglio, page_context.js rileva il clic su Aggiungi e chiede ad Aegis di mostrare le opzioni disponibili. Il processo host verifica l’origine, la scheda attiva e l’ID di entrambe le destinazioni. Il messaggio proveniente dal sito non autorizza alcun download o installazione. L’utente sceglie separatamente se scaricare il pacchetto e se accettarne i permessi.

crx.rs riceve solo un ID di 32 caratteri da a a p. Interroga il servizio di aggiornamento di Google con la versione del runtime, usando solo HTTPS e una lista di host consentiti. Il verificatore segue [crx3.proto](https://chromium.googlesource.com/chromium/src/+/main/components/crx_file/crx3.proto) e [crx_verifier.cc](https://chromium.googlesource.com/chromium/src/+/main/components/crx_file/crx_verifier.cc). Richiede la firma del Web Store di produzione e quella della chiave corrispondente all’ID richiesto. Una rotazione della chiave del Web Store richiede un aggiornamento di Aegis. I pacchetti con sole firme sconosciute vengono rifiutati.

La cartella temporanea accetta fino a 15.000 voci e 384 MiB estratti con un limite di 128 MiB sul download e sul singolo file. Sono esclusi i percorsi Windows ambigui e la cartella riservata _metadata. Il manifest riceve la chiave pubblica verificata per conservare l’ID originale nel caricamento da cartella. Solo dopo l’approvazione dei permessi Aegis ricontrolla l’inventario SHA-256, pubblica la versione e la passa a WebView2. L’origine Store è registrata solo dopo la conferma dell’ID da parte del motore. Il percorso a impronta distinta evita modifiche ai file di un’installazione in uso. La disinstallazione non elimina le cartelle.

I popup espongono solo misure numeriche per il ridimensionamento. Quando una sola pagina HTTPS è aperta nel profilo, popup_tabs.js adatta le richieste di scheda attiva del popup. Filtra i risultati già visibili all’estensione con tabs.query. Non comunica URL dalla barra. In caso di ambiguità o permessi insufficienti lascia la risposta del motore. I service worker mantengono le API native. Il documento statico side_panel.default_path può essere aperto a destra, senza emulare le API di Chrome. L’apertura facoltativa in Chrome avviene con un profilo dedicato, un percorso di programma predefinito e una destinazione generata da un ID valido. Nessun parametro di avvio è ricevuto dal sito.

### Estensioni locali

All’avvio con estensioni attive, la barra e i menu usano il profilo WebView2 denominato AegisShell nella cartella dati PagesWithExtensions. Le pagine, i popup e le estensioni usano il profilo predefinito della stessa cartella. Questo consente di condividere i processi del motore e della grafica. Il costruttore Wry locale richiede che WebView2 accetti il profilo indicato. I pacchetti esterni non vengono mai registrati nel profilo della barra. I popup accettano solo l’origine chrome-extension del pacchetto selezionato. Gli stili interni usano fogli incorporati.

Senza estensioni attive all’avvio, la barra usa WebProfile. Al cambio di modalità shell_profile.rs apre per il tempo necessario una vista di sola lettura dell'interfaccia precedente. Copia in memoria le sole chiavi aegis.* della sua origine locale. Scrive il marcatore shell-shared-v1 solo dopo la verifica della copia, prima di caricare l’interfaccia. La copia precedente rimane sul disco. Una modifica alle estensioni durante la sessione può richiedere un secondo gruppo di processi fino al riavvio.

engine.rs applica opzioni identiche a tutte le viste del processo. In entrambe le modalità --in-process-gpu e la funzione NetworkServiceInProcess2 portano grafica e rete nel processo principale di WebView2: restano il programma Aegis, il processo principale, un renderer per sito, l'archiviazione e Crashpad, che WebView2 non permette di unire. La modalità leggera aggiunge --js-flags=--optimize-for-size, --disable-gpu e --process-per-site. Il file engine-standard le disattiva al successivo avvio. Le schede in pausa da cinque minuti vengono chiuse (`discardIdle` in tabs.js). Il supporto di queste opzioni può variare con WebView2.

aegis-extension-host contiene le chiamate COM WebView2. I callback ritornano al ciclo eventi Tao tramite dati di proprietà dell’app. Il menu filtra lo snapshot in base agli ID registrati da Aegis per escludere componenti di sistema. package.rs legge il manifest, verifica percorsi e limiti e passa alla barra solo dati serializzati. La conferma si riferisce alla cartella selezionata tramite il selettore di sistema. Al momento di installare, il manifest viene riletto e i campi usati per il consenso devono corrispondere. Il codice dei pacchetti locali dipende dalla fiducia dell’utente nella cartella.

bitwarden.rs limita il download a una release indicata in codice. Il digest riguarda l’intero ZIP. Il confronto con i file estratti avviene anche dopo la conferma. Non sono previste API di Aegis per leggere o conservare i dati della cassaforte.

### Password

`passwords.rs` è comune a tutti i sistemi. Contiene archivio, controlli e comandi; `app.rs` e il programma lite gli passano solo viste, scheda corrente e canale degli eventi.

- **Archivio.** `passwords.vault`, nella cartella del profilo: AES-256-GCM con una chiave casuale propria, conservata nello stesso file dopo `runtime::protect` (DPAPI su Windows, `device.key` altrove). La chiave protetta è autenticata insieme al contenuto. Ogni modifica rilegge il file tenendo `passwords.lock`, perché ogni finestra è un processo, e lo sostituisce in modo atomico. Un file illeggibile non viene mai sovrascritto: l'utente può metterlo da parte. Chi esegue programmi con lo stesso account può comunque decifrarlo.
- **Pagine.** `passwords_page.js` gira solo nel documento principale e segnala modulo, posizione del campo e invio. `message` controlla codice casuale del processo, lunghezza, frequenza e tipo; il sito è l'origine esatta che il motore allega al messaggio. Su WebKit le cornici di altri siti usano lo stesso canale e risultano del documento principale: per questo il codice non deve uscire dallo script. Lo script prende il canale nativo prima che parta la pagina, perché `window.ipc` cerca `window.chrome` o `window.webkit` a ogni invio, e gira in modalità strict. Le cornici interne e i popup non sono coperti.
- **Salvataggio.** Dopo l'invio Rust controlla per circa 18 secondi se c'è ancora un campo password. Chiede solo quando è sparito, così un accesso fallito non propone nulla. La password resta in Rust: la barra riceve sito e nome utente.
- **Compilazione.** Il suggerimento è un pannello nativo sopra la pagina, che il sito non può leggere né cliccare. Dopo la scelta Rust confronta l'origine attuale della scheda con quella salvata, e lo script la ricontrolla prima di toccare i campi. Un documento isolato con `sandbox` ha l'indirizzo del sito ma non la sua origine: riceve un `__aegisLogin` che non fa nulla, così non può definirne uno falso. Se non c'è niente da compilare il pulsante nella barra sparisce, perché era rimasto dalla pagina precedente.
- **Barra.** `passwords.js` riceve una password in chiaro soltanto per «Mostra» e per il generatore, e non la salva. La copia la fa Rust: su Windows resta fuori dalla cronologia degli appunti. Dopo 30 secondi, o alla chiusura, gli appunti si svuotano se contengono ancora quel testo.
- **Finestre private.** Lo script non viene inserito e l'archivio non viene aperto.
- **Sincronizzazione.** Le password ne restano fuori: la barra salva in `localStorage` l'ultima copia ricevuta e le versioni già distribuite vi scriverebbero in chiaro anche una raccolta di password.

WebView2 non salva più password proprie; quelle che aveva già salvato restano nel suo profilo e continua a proporle. La prova sull'eseguibile è `installer/passwords-e2e.cjs`.

### Ciclo di vita di una scheda

1. La barra crea un identificatore progressivo. Una nuova scheda locale o una scheda sospesa non richiede una WebView del sito.
2. La richiesta di navigazione imposta pending. La barra, la duplicazione e il recupero usano questa destinazione finché il browser comunica l'URL. Rust controlla l'indirizzo prima di aprirlo e filtra anche le navigazioni della WebView.
3. I messaggi di pagina riportano l'identificatore di origine. Gli eventi di una vista già rimossa vengono scartati. La barra aggiorna la cronologia di sessione alla fine del caricamento se abilitata. Il browser sottostante può conservare altri dati nel profilo.
4. La chiusura invalida il menu aperto e rimuove la vista. Quando la cronologia è attiva, Aegis conserva in memoria fino a 20 record con indirizzo, titolo, posizione, ora, stato fissato e zoom. La riapertura assegna nuovi identificatori. Il recupero collettivo attiva solo la prima scheda.
5. Il ripristino all'avvio è un'opzione separata. In localStorage vengono salvati gli indirizzi delle schede web aperte con titolo, stato fissato, zoom e indice attivo. I campi di ricerca delle nuove schede e l'elenco delle schede chiuse restano in memoria.
