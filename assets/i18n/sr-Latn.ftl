# The Serbian (Latin) catalogue.
#
# The same keys as `en.ftl` — **every** key of every catalogue, which the test
# `crates/emuterra-session/tests/i18n.rs::every_key_is_in_every_catalogue`
# says. A key this file does not have is shown in English and the program
# says so; a key the English catalogue does not have either is shown as the
# key itself.
#
# Format: Project Fluent (https://projectfluent.org/), in the subset the
# in-tree reader understands — see `en.ftl` for the whole of it.

# The seven labels of the menu bar.
menu-terminal = &Terminal
menu-sessions = &Sesije
menu-view = &Prikaz
menu-tools = &Alati
menu-settings = Pod&ešavanja
menu-macros = &Makroi
menu-help = P&omoć

# Dugmad alate trake. Ključ dugmeta je njegov **identitet**: mapa klikova,
# tabela radnji i tabela ikona se po njemu indexiraju, a rečenica ispod je ono
# što dugme **ispisuje** — pa se dve stvari ne mogu razićiiti.
toolbar.session = Sesija
toolbar.sessions = Sesije
toolbar.view = Prikaz
toolbar.split = Podeli
toolbar.multi-exec = Paralelno
toolbar.tunneling = Tuneli
toolbar.close-all-tabs = Zatvori sve
toolbar.settings = Podešavanja
toolbar.help = Pomoć
toolbar.exit = Izlaz
toolbar.session-tooltip = Otvori lokalnu terminalsku sesiju.
toolbar.sessions-tooltip = Prikaži sačuvane sesije i nedavne veze.
toolbar.view-tooltip = Otvori opcije prikaza i rasporeda panela.
toolbar.split-tooltip = Izaberi raspored podeljenog terminala.
toolbar.multi-exec-tooltip = Izaberi terminale za paralelni unos komandi.
toolbar.tunneling-tooltip = Upravljaj SSH prosleđivanjem portova i tunelima.
toolbar.close-all-tabs-tooltip = Zatvori sve kartice. Prozor ostaje otvoren.
toolbar.settings-tooltip = Promeni podešavanja aplikacije i terminala.
toolbar.help-tooltip = Otvori pomoć, komande i informacije o aplikaciji.
tab.new-local-shell = Nova lokalna ljuska
tab.home = Početna

# Redovi sedam padajućih menija trake. Ključ reda je `menu-<meni>.<red>` —
# uz ključ svog menija, da se meni i njegovi redovi sortiraju zajedno.
menu-terminal.new-local-terminal = &Nova lokalna ljuska
menu-terminal.new-window = Nov &prozor
menu-terminal.commands = &Komande…
menu-terminal.shell-integration = &Shell integracija…
menu-terminal.close-tab = &Zatvori karticu
menu-terminal.close-all-tabs = Zatv&ori sve kartice
menu-terminal.exit = &Izlaz
menu-sessions.new-session = &Nova sesija…
menu-sessions.manage-hosts = &Upravljanje hostovima…
menu-sessions.import-from-ssh-config = U&voz iz SSH konfiguracije…
menu-sessions.import-from-another-program = Uv&oz iz drugog programa…
menu-sessions.session-browser = &Pregledač sesija
menu-sessions.export-sessions = &Izvoz sesija…
menu-sessions.files = &Fajlovi…
menu-view.show-sidebar = &Prikaži bočnu traku
menu-view.clear-scrollback-and-screen = &Obriši istoriju
menu-view.split-vertically = Po&deli vertikalno
menu-view.split-horizontally = Pod&eli horizontalno
menu-view.split-into-four = Pode&li na četiri
menu-view.tile-tabs-2-columns = &Kartice u mreži — 2 kolone
menu-view.tile-tabs-2-rows = K&artice u mreži — 2 reda
menu-view.tile-tabs-2x2 = Ka&rtice u mreži — 2×2
menu-view.tile-tabs-3x3 = Kar&tice u mreži — 3×3
menu-view.tile-tabs-4x4 = Kart&ice u mreži — 4×4
menu-view.multi-execution-mode = Re&žim višestrukog izvršavanja
menu-view.single-view = &Jedan prikaz
menu-view.ai-agent-activity = Aktivnost AI agenta
menu-tools.command-palette = Paleta &komandi…
menu-tools.generate-a-key = &Napravi ključ…
menu-tools.ssh-config-diagnostics = &Dijagnostika SSH konfiguracije…
menu-tools.port-forwarding = &Tuneli…
menu-tools.run-on-many-hosts = P&okreni na više hostova…
menu-settings.preferences = &Podešavanja…
menu-settings.keybindings = P&rečice na tastaturi…
menu-settings.technical-names = Prikaži &tehnička imena
menu-settings.copy-key = &Kopiraj ključ
menu-macros.record-a-macro = &Snimi makro…
menu-macros.open-library = Biblioteka &makroa…
menu-macros.stop-recording = &Zaustavi snimanje
menu-help.help = &Pomoć
menu-help.first-run = &Vodič za početak
menu-help.about = &O programu Emuterra
menu-help.check-for-updates = P&roveri ažuriranja…
menu-help.licences = &Licence

# Redovi kontekstnih menija. Ključ reda je `context.<red>`; red koji se
# pojavljuje u više tabela (podela, Preimenuj…, Obriši…) ima jedan ključ i jednu
# rečenicu, jer je to jedan red gde god se nacrta.
context.copy = &Kopiraj
context.paste = &Nalepi
context.paste-and-import = N&alepi i uvezi
context.select-all = &Izaberi sve
context.select-word = I&zaberi reč
context.select-line = Iza&beri red
# **Pokret** koji dva reda ispisuju u koloni tastera umesto kombinacije.
# Kolona je kolona čoveka, pa su i reči u njoj iz kataloga.
context.select-word.hint = dupli klik
context.select-line.hint = trostruki klik
context.select-to-line-start = Izab&eri do početka reda
context.select-to-line-end = Izabe&ri do kraja reda
context.copy-as-html = K&opiraj kao HTML
context.clear-scrollback-and-screen = Obri&ši istoriju
context.find = Na&đi…
context.split-here = Pode&li ovde
context.split-vertically = Po&deli vertikalno
context.split-horizontally = &Podeli horizontalno
context.mark-prompt = Ozna&či komandni znak
context.syntax-highlighting = I&sticanje sintakse
context.syntax-definitions = De&finicije sintakse…
context.re-run-last-command = Pono&vo pokreni poslednju komandu
context.ask-ai = Pi&taj AI…
context.copy-with-colours = Kopira&j sa bojama
context.move-to-window = Pre&mesti u prozor…
# **Razlog** zašto je red siv: proces nema drugi prozor, pa nema ni u koji
# prozor bi se okno premestilo. Reči su u **sopstvenoj** koloni reda — meni kaže
# šta nedostaje pored reda koji to traži.
context.move-to-window.disabled = nema drugog prozora
context.connect = &Poveži
context.duplicate = &Dupliraj
context.rename = P&reimenuj…
context.sftp-duplicate = Dup&liraj…
context.move-to-folder = Pr&emesti u fasciklu…
context.delete = O&briši…
files-tool.more = Još…
context.edit-host = Iz&meni sesiju…
context.rotate-key = Ro&tiraj ključ…
context.open-files = Otvori u fajlovima
context.forget-password = &Zaboravi lozinku
context.install-key = &Instaliraj ključ…
context.new-session-in-this-folder = &Nova sesija u ovoj fascikli…
context.new-subfolder = N&ova potfascikla…
context.rotate-keys-in-group = Ro&tiraj ključeve u grupi…
context.install-key-in-group = &Instaliraj ključ u grupi…
context.folder-key = &Ključ fascikle…
context.new-session = &Nova sesija…
context.new-folder = No&va fascikla…
context.import-from-ssh-config = &Uvoz iz SSH konfiguracije…
context.sort-manual = Redosled: &ručni
context.sort-name = Redosled: po imenu &A–Z
context.sort-name-desc = Redosled: po imenu &Z–A
context.sort-host = Redosled: po &hostu
context.open = &Otvori
context.download = &Preuzmi…
context.upload = O&tpremi…
context.upload-folder = Otpremi f&asciklu…
context.permissions = &Dozvole…
context.properties = Svo&jstva
context.copy-path = &Kopiraj putanju
context.go-to = &Idi na…
context.refresh = O&sveži
context.up = Gore
context.broadcast-to-this-tab = &Šalji u ovu karticu
context.tab-move-to-new-window = &Premesti u nov prozor
context.close-tab = &Zatvori karticu
context.close-all-tabs = Zatvori &sve kartice
context.reopen-closed-tab = Ponovo otvori zatvorenu karticu
context.rename-tab = Preimenuj karticu…
context.tab-colour = Boja kartice
context.tab-colour-none = &Bez boje
context.tab-colour-red = &Crvena
context.tab-colour-orange = &Narandžasta
context.tab-colour-yellow = &Žuta
context.tab-colour-green = Zel&ena
context.tab-colour-teal = &Tirkizna
context.tab-colour-blue = &Plava
context.tab-colour-indigo = &Indigo
context.tab-colour-gray = &Siva
status.tab-colour-cleared = Boja kartice je uklonjena
status.tab-colour-set = Boja kartice je postavljena na { $colour }
tab.tooltip-with-destination = { $title } — odredište: { $destination }
tab.shared-connection = deljena veza
tab.agent-tooltip = AI agent: { $tool }
notice.run-finished = Pokretanje na više hostova je završeno: uspešnih { $ok }, neuspešnih { $failed }.
notice.key-installed = Ključ je instaliran na { $host }.
notice.key-install-failed = Instaliranje ključa na { $host } nije uspelo. Razlog je u detaljima.
notice.key-rotated = Ključ za { $host } je zamenjen.
notice.key-rotate-failed = Zamena ključa za { $host } nije uspela. Razlog je u detaljima.
notice.deleted-undo = Obrisano: { $what } — Poništi
notice.undo-complete = Vraćeno: { $what }
notice.undo-failed = Vraćanje nije uspelo: { $reason }
notice.undo-conflict = Stavka sa tim imenom već postoji.
context.tunnel-start = &Pokreni
context.tunnel-stop = Za&ustavi
context.tunnel-duplicate = &Dupliraj
context.tunnel-edit = &Izmeni tunel…
context.tunnel-delete = Obri&ši tunel…
context.macro-play = &Pokreni makro
context.macro-edit = &Izmeni makro…
context.macro-rename = Pre&imenuj makro…
context.macro-duplicate = &Dupliraj makro
context.macro-export = Iz&vezi makro…
context.macro-delete = Obri&ši makro…
context.single-terminal-mode = &Režim jednog terminala
context.split-into-four = P&odeli na četiri
context.split-with-same-host = &Novo okno: isti host
context.split-with-local = Novo okno: lo&kalna ljuska
context.split-with-bookmark = Novo okno: o&znaka…

# Šest ugrađenih redova podmenija za isticanje sintakse.
syntax-preset.none = Bez isticanja
syntax-preset.standard = Standardne ključne reči
syntax-preset.unix-shell = Unix skripta shella
syntax-preset.cisco = Cisco (mrežna konfiguracija)
syntax-preset.perl = Perl sintaksa
syntax-preset.sql = SQL sintaksa

# The tabs of the window: the home page and the four of the side strip.
tab-home = Početna
tab-sessions = Sesije
tab-tools = Alati
tab-macros = Makroi
tab-sftp = SFTP

# The buttons the panels share.
button-cancel = Otkaži
button-copy = Kopiraj
button-connect = Poveži
button-save = Sačuvaj
button-close = Zatvori
button-quit = Izađi
button-accept = Dozvoli
button-apply = Primeni
button-create = Napravi
button-edit = Izmeni…
button-export = Izvezi
button-replace = Zameni
button-import = Uvezi
button-ok = U redu
button-open = Otvori
button-unlock = Otključaj
button-move = Premesti
button-split = Podeli

# The prompts the transport asks.
prompt.attempts-left-one = Preostao je { $count } pokušaj.
prompt.attempts-left-few = Preostala su { $count } pokušaja.
prompt.attempts-left-many = Preostalo je { $count } pokušaja.
prompt.stored-in = Sačuvano u { $where }.

# The panes that move between windows.
detach.choose-title = Premeštanje u prozor
detach.choose-first = Prvo izaberite prozor.
detach.new-window = Nov prozor
detach.only-pane = Ovaj prozor ima jedan panel — nema šta da se prebaci.
detach.no-pane = Nema panela koji bi se prebacio.

# The close question.
close.confirm-title = Zatvoriti ovaj prozor?
close.confirm-text = Ovaj prozor ima otvorene sesije. Zatvaranje ih prekida.
close.transfers-one = Biće otkazan { $count } nezavršen prenos.
close.transfers-few = Biće otkazana { $count } nezavršena prenosa.
close.transfers-many = Biće otkazano { $count } nezavršenih prenosa.
close.recording-text = Snimanje makroa „{ $name }“ je u toku. Zatvaranjem se čuva.
quit.confirm-title = Zatvoriti Emuterra?
quit.confirm-text = Ovaj prozor ima otvorene sesije. Izlazak ih prekida.
quit.recording-text = Snimanje makroa „{ $name }“ je u toku. Izlaskom se čuva.
session.connect-failed = Nije uspelo povezivanje sa { $name }.
session.connect-failed-bookmark = Nije uspelo povezivanje sa { $target } ({ $name }).
session.stopped = Sesija sa { $name } je prekinuta.
session.stopped-note = Sesija je prekinuta: { $name } — pritisnite R za ponovno povezivanje
session.disconnected-reason = SSH veza je zatvorena.
# Konekcije iz konfiguracije hosta.
session.forward-not-started = Konekcija iz konfiguracije nije pokrenuta: { $reason }
session.forwards-no-runtime = Ovaj prozor ne može pokrenuti konekcije iz konfiguracije — program instalira runtime za tunele.
session.dismissed-note = Veza sa { $name } je prekinuta. Pritisnite R ili Enter za ponovno povezivanje.
session.retry-countdown = Veza je prekinuta. Ponovno povezivanje za { $seconds } s — pritisnite R ili Enter za pokušaj, Esc za sklanjanje.
session.reconnect-failed = Ponovno povezivanje sa { $name } nije uspelo: { $reason }
tab.disconnected-tooltip = Veza je prekinuta: { $reason }
session.retry-hint = Pritisnite R, Enter ili razmak, ili kliknite dugme, da pokušate ponovo.
session.retry-button = Pokušaj ponovo
session.reconnect-button = Poveži ponovo
session.connect-button = Poveži
close-tab.confirm-title = Zatvoriti ovu karticu?
close-tab.confirm-text = Kartica drži živu vezu. Zatvaranje prekida sesiju.
close-all-tabs.confirm-title = Zatvoriti sve kartice?
close-all-tabs.confirm-text = Bar jedna kartica drži živu vezu. Zatvaranje kartica prekida te sesije. Prozor ostaje otvoren.

# The forwarding question.
agent-forward.heading = Poslati agenta na { $host }?
agent-forward.risk = Slanje znači ovo: program na tom hostu može da koristi vaše ključeve dok ste povezani.
agent-forward.forward = Pošalji agenta
agent-forward.title = Prosleđivanje agenta
agent-forward.leave-heading = Ostavi ovaj ključ u agentu?
agent-forward.leave-body = Ključ ostaje u vašem agentu dok ga ne uklonite, i svaki program koji može da dopre do agenta može da ga koristi.
agent-forward.leave = Ostavi ga u agentu
agent-forward.add-title = Dodavanje ključa agentu
agent-forward.not-this-question = Nije ovo pitanje
agent-forward.not-this-question-body = Ovaj panel je pozvan da nacrta { $what }, a dobio je nešto drugo, pa nema šta da prikaže. Zahtev je odbijen.
agent-forward.what-forwarding = pitanje o slanju agenta
agent-forward.what-add-keys = pitanje o dodavanju ključeva agentu

# The AI panel.
ai-panel.title = Predložena komanda
ai-panel.edit-title = Izmena komande
ai-panel.changes-system = Komanda menja sistem.
ai-panel.why = Zašto: { $reason }.
ai-panel.command = Komanda
ai-panel.run-here = Pokreni ovde
ai-panel.reject = Odbaci
ai-panel.origin-gone = AI: sesija iz koje potiče ovaj predlog ne postoji — komanda nije pokrenuta

# The AI palette.
ai-palette.title = AI paleta
command-palette.title = Pokretanje komande
command-palette.query = Pretraži komande
command-palette.empty = Nijedna komanda se ne poklapa
command-palette.find-in-scrollback = Traži u istoriji ispisa
command-palette.broadcast = Šalji unos u sve panele
command-palette.kind-action = Radnja
command-palette.kind-host = Host · Poveži
command-palette.kind-recent = Nedavno odredište
command-palette.kind-tab = Otvorena kartica · Prebaci
command-palette.kind-pane = Otvoreni panel · Prebaci
command-palette.kind-setting = Podešavanje · Idi na
command-palette.tab-number = Kartica { $n }
ai-palette.explain-last-command = Objasni poslednju komandu
ai-palette.make-command = Napravi komandu
ai-palette.fix-error = Ispravi grešku
ai-palette.explain-selection = Objasni selekciju
ai-palette.translate = Prevedi
ai-palette.summarise = Sažmi
ai-palette.strengthen-prompt = Ojačaj prompt
ai-palette.disabled = AI pomoćnik je isključen u podešavanjima, pa paleta nije dostupna
ai-palette.chosen = { $action } je radnju koju ste izabrali — ništa još nije poslato
ai-palette.asking = Pitam model za radnju { $action } — ništa se ne upisuje u sesiju
ai-palette.no-provider = Nijedan AI provajder nije dostupan, pa ništa nije pitano
ai-palette.no-profile-title = Nema AI profila
ai-palette.no-profile = AI profil nije podešen — Podešavanja → AI da biste ga dodali.
ai-palette.no-profile-open = Otvori Podešavanja → AI
ai-palette.no-action = Ta radnja ne postoji
ai-palette.no-selection = Ask AI traži selekciju — označite tekst koji želite da pomoćnik vidi
ai-palette.invalid-selection = Selekcija više nije važeća — označite tekst ponovo
ai-palette.empty-selection = Selekcija ne sadrži tekst za slanje

# The shell-integration panel.
shell-integration.title = Instaliranje shell integracije
shell-integration.copy = Kopiraj snippet
shell-integration.install = Instaliraj
shell-integration.uninstall = Ukloni
shell-integration.status = Ubacivanje: { $mode } · blok: { $block } · rc fajl: { $path } · rezervne kopije: { $backups }.
shell-integration.block-yes = instaliran
shell-integration.block-no = nije instaliran
shell-integration.status-problem = { $facts } — { $problem }
shell-integration.pending-install = Promena koju Instaliranje pravi u { $path }.
shell-integration.pending-uninstall = Promena koju Uklanjanje pravi u { $path }.
shell-integration.nothing-to-install = Nema šta da se instalira — blok je već tu.
shell-integration.nothing-to-remove = Nema bloka za uklanjanje.
shell-integration.nothing-to-remove-at = Nema bloka za uklanjanje u { $path }.
shell-integration.snippet-title = Snippet za udaljeni host (program nikada ne piše na njega)
shell-integration.no-settings = Fajl podešavanja nije poznat, pa skripta ne može da se upiše.
shell-integration.script-not-written = Skripta ne može da se upiše u { $where }: { $why }.
shell-integration.already-installed = Shell integracija je već instalirana u { $path }.
shell-integration.installed = Shell integracija je instalirana u { $path }.
shell-integration.removed = Shell integracija je uklonjena iz { $path }.

# The command list.
commands-dialog.title = Komande

# Stranice Tunnels i MultiExec.
# **Odbijanja** stranice Tunnels: rečenica je iz kataloga, a zapisivanje
# jezgre ostaje u zapisu.
commands-dialog.empty = još nema komandi — shell integracija označava upite, a shell bez nje ne označava ništa

# The new-session form.
connect-dialog.title = Nova sesija
connect-dialog.save-title = Sačuvaj sesiju
connect-dialog.edit-title = Izmena sesije
connect-dialog.name = Ime
connect-dialog.host = Host
connect-dialog.port = Port
connect-dialog.user = Korisnik
connect-dialog.identity-file = Fajl ključa
connect-dialog.browse = Pregledaj…
connect-dialog.key-filter = Fajlovi ključeva
connect-dialog.all-files = Svi fajlovi
connect-dialog.proxy-jump = Posredni host (ProxyJump)
connect-dialog.password = Lozinka
connect-dialog.auth-mode = Čuvanje lozinke
connect-dialog.auth-mode-not-the-schema-s = Način prijave nije iz šeme: { $why }.
connect-dialog.legacy-algorithms = Stari algoritmi
connect-dialog.save-as-bookmark = Sačuvaj kao oznaku
connect-dialog.bookmark-name = Ime oznake
connect-dialog.folder = Fascikla
local-shell.default = Podrazumevana ljuska
local-shell.new = Nova lokalna ljuska
local-shell.choice = Izbor lokalne ljuske
local-shell.cmd = Komandna linija
local-shell.powershell = PowerShell
local-shell.pwsh = PowerShell 7 (pwsh)
local-shell.wsl = WSL
local-shell.choice-unavailable = Ovaj izbor lokalne ljuske nije dostupan na ovom sistemu.

# The **bookmark extras**: the tags of a bookmark and the tag
# filter.

# The **bulk edit** of several bookmarks at once.

# The **import checklist** — the hosts of a source and the ones to import.

# The **presets** for new bookmarks.

# The ssh-config diagnostics.
diagnostics-dialog.title = Dijagnostika ssh konfiguracije
diagnostics-dialog.clean = Nema problema u ssh konfiguraciji.
diagnostics-dialog.copy-location = Kopiraj mesto

# The **notices**: the facts with a lifetime.
notice.transfer-finished = { $name } — preneto
notice.key-saved = ključ { $path } je sačuvan
notice.host-key-pinned = ključ hosta { $host } je priključen

# The **Commands page**: the page's own words.
commands-page.tab-title = Komande
commands-page.summary-one = { $count } komanda — najnovija prva
commands-page.summary-few = { $count } komande — najnovije prve
commands-page.summary-many = { $count } komandi — najnovije prve
commands-page.detail = { $status } · { $age } linija unazad
commands-page.exit = izlaz { $code }
commands-page.running = u toku
commands-page.finished = završeno
commands-page.no-text = (bez teksta)
commands-page.refusal = istorija ima { $rows } linija; lista komandi je ograničena na { $bound } linija
commands-page.no-pane = nema okna čiji se komande mogu nabrojati

# The **Diagnostics page**: the page's own words.
diagnostics-page.tab-title = Dijagnostika
diagnostics-page.summary-one = { $count } problem u { $file }
diagnostics-page.summary-few = { $count } problema u { $file }
diagnostics-page.summary-many = { $count } problema u { $file }
diagnostics-page.start-up-note-one = { $count } problem u ssh konfiguraciji — Alati → Dijagnostika SSH konfiguracije
diagnostics-page.start-up-note-few = { $count } problema u ssh konfiguraciji — Alati → Dijagnostika SSH konfiguracije
diagnostics-page.start-up-note-many = { $count } problema u ssh konfiguraciji — Alati → Dijagnostika SSH konfiguracije
diagnostics-page.opened = otvoreno { $location }
diagnostics-page.copied = kopirano { $location }
diagnostics-page.no-such-finding = nema takvog nalaza
diagnostics-page.nothing-to-open = nema nalaza za otvaranje
diagnostics-page.nothing-to-copy = nema nalaza za kopiranje
diagnostics-page.no-config = ovaj prozor ne zna gde je ssh konfiguracija
# **Red renderera**: rezervna putanja koju je prozor uzeo kad mu GPU površina
# nije mogla da se pokaže. To je **činjenica o prozoru** a ne problem u
# konfiguraciji, pa ima svoj red i svoju oznaku. Rečenica u redu je prozorova
# (`software.surface-refused`), pa strana, zapis i obaveštenje kažu istu
# stvar.
diagnostics-page.renderer-row = Iscrtavač

# The keybindings panel. The **Keybindings page**'s own title: the table of
# rebindable actions is a **tab** in the strip now.
keybindings-page.title = Prečice tastature
keybindings-page.col-action = Radnja
keybindings-page.col-shortcut = Prečica
keybindings-page.col-scope = Oblast
keybindings-page.scope-global = Svuda
keybindings-page.scope-window = Prozor
keybindings-page.scope-pane = Terminal
keybindings-page.scope-dialog = Dijalozi
keybindings-page.scope-files = Fajlovi
keybindings-page.shortcut-changed = { $shortcut } (izmenjeno)
# The **Keybindings page**'s search field — what it says when it is empty.
keybindings-page.search-placeholder = Pretraži radnje
keybindings-dialog.summary-one = { $count } radnja — izaberi jednu i pritisni Snimi da vežeš taster
keybindings-dialog.summary-few = { $count } radnje — izaberi jednu i pritisni Snimi da vežeš taster
keybindings-dialog.summary-many = { $count } radnji — izaberi jednu i pritisni Snimi da vežeš taster
keybindings-dialog.detail = { $sequence } · { $context } · { $source }
keybindings-dialog.record = Snimi
keybindings-dialog.reset = Vrati
# The **confirm** the *Reset* asks before a binding is thrown away.
keybindings-dialog.reset-confirm-title = Vraćanje precice
keybindings-dialog.reset-confirm-message = { $action } se vraća na podrazumevanu precicu. Ona koju ima sada se gubi.
keybindings-dialog.recording = pritisni taster za { $action }…
keybindings-dialog.pending = { $step } … čeka se drugi taster akorda
keybindings-dialog.recorded = { $action } = { $sequence }
keybindings-dialog.reset-done = { $action } je vraćen na { $sequence }
keybindings-dialog.conflict = { $sequence } je već vezan za { $owner }
keybindings-dialog.nothing-chosen = nijedna radnja nije izabrana
keybindings-dialog.no-such-action = nema radnje po imenu { $action }
keybindings-dialog.cancelled = snimanje je prekinuto
keybindings-dialog.press-record = pritisni Snimi da vežeš taster izabranoj radnji

# The export form.
export-dialog.replace-warning = Datoteka { $file } već postoji. Pritisnite Zameni da biste je prepisali.
export-dialog.title = Izvoz sesija
export-dialog.title-for-one = Izvoz { $count } sesije
export-dialog.title-for-few = Izvoz { $count } sesije
export-dialog.title-for-many = Izvoz { $count } sesija
export-dialog.the-sessions-the-folder-tree = Sesije, stablo fascikli i — samo kada se zatraži — lozinke.
export-dialog.format = Format
export-dialog.file = Fajl
export-dialog.folder-empty-all = Fascikla (prazno = sve)
export-dialog.include-passwords = Uključi lozinke
export-dialog.export-passphrase = Lozinka za izvoz
export-dialog.write-them-in-plain-text = Zapiši ih kao običan tekst

# **Sažetak izvoza sesija**: redovi koje panel pokazuje pre nego što se fajl
# upiše. Rečenice su **kataloga**, pa srpski prozor kaže na srpskom — a komandna
# linija ih kaže na engleskom, iz istih redova.
#
# **Izbrojani** redovi uzimaju red koji naziva množinsko pravilo kataloga
# (`plural.rule`): jedan red za *jedan*, jedan za *nekoliko* i jedan za *mnogo*.
# Svaki red grupe nosi **iste promenljive** — poziv popunjava promenljive reda
# koji nazove. **Ime formata** — tehničko ime, i kataloga je: sažetak prozora ga
# kaže na jeziku čitaoca, a komandna linija na engleskom, iz istog reda.
export-format.emuterra = Emuterra (.emtexport, šifrovano)
export-format.json = JSON
export-format.csv = CSV
export-format.xlsx = Excel (.xlsx)
export-format.mxtsessions = .mxtsessions
export-format.mremoteng = mRemoteNG (confCons.xml)
export-format.putty = PuTTY (.reg)
export-summary.format = format: { $format }
export-summary.hosts-one = { $count } host
export-summary.hosts-few = { $count } hosta
export-summary.hosts-many = { $count } hostova
export-summary.passwords-none = bez lozinki
export-summary.passwords-one = { $with } sa lozinkom, { $without } bez lozinke
export-summary.passwords-few = { $with } sa lozinkom, { $without } bez lozinke
export-summary.passwords-many = { $with } sa lozinkom, { $without } bez lozinki
export-summary.folders-one = { $count } fascikla — { $tree }
export-summary.folders-few = { $count } fascikle — { $tree }
export-summary.folders-many = { $count } fascikli — { $tree }
# Šta svaki format radi sa stablom fascikli. Redovi `whole` i `nested` zadržavaju
# prazne fascikle, pa nemaju `{ $empty }` dopunu; dva koja spljošćavaju stablo
# nose je.
export-summary.tree-whole = celo stablo: redosled, prazne fascikle i ključ svake fascikle
export-summary.tree-nested-json = ugnježđeno, prazne fascikle i ključevi fascikli su uključeni
export-summary.tree-nested-mxtsessions = fascikle .mxtsessions, prazne uključene; ključevi fascikli se ne prenose
export-summary.tree-nested-mremoteng = kontejneri mRemoteNG-a, prazni uključeni; ključevi fascikli se ne prenose
export-summary.tree-column = spljošteno u kolonu `folder` sa punom putanjom{ $empty }
export-summary.tree-prefix = spljošteno: PuTTY nema fascikle, pa je fascikla prefiks imena (`PROD/web-1`){ $empty }
# Dopuna koja stoji uz dva reda stabla koji gube prazne fascikle. To je **dopuna**
# a ne rečenica, i svojim tačka-zarezom to i kaže.
export-summary.empty-folders-one = ; { $count } prazna fascikla nije preneta
export-summary.empty-folders-few = ; { $count } prazne fascikle nisu prenete
export-summary.empty-folders-many = ; { $count } praznih fascikli nije preneseno
# **Napomene**: upozorenja i granice formata, po jedan red.
export-summary.note-no-passwords-mxtsessions = bez lozinki: .mxtsessions fajl nema polje za lozinku, pa sačuvane lozinke se ne prenose
export-summary.note-no-passwords-putty = bez lozinki: PuTTY ne čuva lozinke
export-summary.note-plaintext = UPOZORENJE: lozinke se zapisuju kao običan tekst — ko može da pročita fajl, može da pročita i njih
export-summary.note-mremoteng = lozinke se šifruju onako kako to radi mRemoteNG; sa mRemoteNG-ovom podrazumevanom glavnom lozinkom to je zakamufliranje, a ne zaštita
export-summary.note-encrypted = šifrovano lozinkom za izvoz (argon2id + XChaCha20-Poly1305); bez te lozinke fajl se ne može pročitati
export-summary.note-aliases-one = { $count } host pokazuje na ~/.ssh/config alias; upisane vrednosti su one koje daje konfiguracija ove mašine
export-summary.note-aliases-few = { $count } hosta pokazuju na ~/.ssh/config alias; upisane vrednosti su one koje daje konfiguracija ove mašine
export-summary.note-aliases-many = { $count } hostova pokazuje na ~/.ssh/config alias; upisane vrednosti su one koje daje konfiguracija ove mašine
export-summary.note-mxtsessions-unverified = Izvoz u .mxtsessions nije potpuno pouzdan: proverite rezultat posle uvoza
export-summary.note-mremoteng-key = mRemoteNG čuva SSH ključ u PuTTY sesiji, pa putanje privatnih ključeva nisu prenete
export-summary.note-putty-key = PuTTY čita .ppk ključeve: putanja ključa se zapisuje kakva jeste, a OpenSSH ključ mora da se konvertova sa PuTTYgen

# The folder's key.
folder-key-dialog.title = Ključ fascikle
folder-key-dialog.title-for = Ključ fascikle — { $path }
folder-key-dialog.its-hosts-get = Njeni hostovi dobijaju { $target }.
folder-key-dialog.only-the-hosts-directly-in = Samo hostovi koji su pravo u ovoj fascikli; potfascikla ima svoj ključ.
folder-key-dialog.key-file = Fajl ključa
folder-key-dialog.use-this-file = Koristi ovaj fajl
folder-key-dialog.generate-for-this-folder = Napravi za ovu fasciklu
folder-key-dialog.clear = Očisti
folder-key-dialog.browse = Pregledaj…

# The help and the about panel.
help.title = Pomoć — tastatura i miš
help.about-title = O programu Emuterra
help.keyboard-heading = Tastatura
help.mouse-heading = Miš
help.the-window = Prozor
help.close-the-window = Izađi iz programa Emuterra
help.this-panel = Ovaj panel
help-page.tab-title = Pomoć
help-page.search-placeholder = Pretražite tastere i miš
help-page.about = O ovom izdanju: verzija, putanje i licenca
help-page.about-header = O ovom izdanju
help.notices-missing = Fajl sa obaveštenjima nije nađen pored programa.
help.telemetry-off = telemetrija je isključena: ovaj program ništa ne šalje
help.telemetry-on-crash-off = telemetrija je uključena, izveštavanje o padovima je isključeno: fajlovi o padovima ostaju na ovom računaru
help.telemetry-on-crash-ask = telemetrija je uključena, izveštavanje o padovima pita: svaki izveštaj se prikaže pre nego što bilo šta napusti ovaj računar
help-page.shortcuts = Prečice na tastaturi
help-page.more-rows-one = još { $count } red ispod
help-page.more-rows-few = još { $count } reda ispod
help-page.more-rows-many = još { $count } redova ispod
help-page.no-hits = Nema ničega što odgovara na „{ $query }“.
help.quit-the-window = zatvara sve prozore i prekida njihove sesije
help.open-this-page = ova stranica se otvara
help.mouse.right-click = Desni klik
help.mouse.right-click-what = nalepljuje ili otvara kontekstni meni, prema podešavanju; Ctrl+desni klik uvek otvara meni, Shift+desni klik uvek nalepljuje
help.mouse.middle-click = Srednji klik
help.mouse.middle-click-what = zalepi
help.mouse.ctrl-wheel = Ctrl+koločić
help.mouse.ctrl-wheel-what = veličina teksta terminala
help.mouse.shift-end = Shift+End
help.mouse.shift-end-what = nazad na živi kraj
help.mouse.shift-page = Shift+PageUp / Shift+PageDown
help.mouse.shift-page-what = listaju istoriju za jednu stranu
help.mouse.shift-home = Shift+Home
help.mouse.shift-home-what = na najstariju liniju

# Ključ je **identitet** reda — tabela ga drži, a slikar rečenicu čita odavde.
help.bindings.new-tab = Nova kartica
help.bindings.close-tab = Zatvori karticu
help.bindings.split-vertically = Podeli vertikalno
help.bindings.split-horizontally = Podeli horizontalno
help.bindings.focus-cycle = Kruženje fokusa
help.bindings.focus-pane-cycle = Kruženje fokusa panela
help.bindings.swap-pane = Zameni panel
help.bindings.session-browser = Pregledač sesija
help.bindings.quick-connect = Brzo povezivanje
help.bindings.show-sidebar = Prikaži bočnu traku
help.bindings.tunnels-panel = Panel tunela
help.bindings.terminal-search = Pretraga terminala
help.bindings.broadcast = Emitovanje (unos u sve)
help.bindings.parallel-exec-dialog = Dijalog paralelnog izvršavanja
help.bindings.copy = Kopiraj
help.bindings.paste = Zalepi
help.bindings.clear-screen = Očisti ekran
help.bindings.zoom = Uvećaj/smanji
help.bindings.font-size-reset = Reset veličine fonta
help.bindings.repeat-last-command = Ponovi poslednju komandu
help.bindings.reload-ssh-config = Ponovo učitaj SSH konfiguraciju
help.bindings.profile-fps = Profil (FPS)
help.bindings.new-window = Nov prozor
help.bindings.detach-session = Odvoj sesiju
help.bindings.help = Pomoć
help.bindings.open-menu-bar = Otvori traku menija
help.bindings.focus-region-forward = Fokus regiona napred
help.bindings.focus-region-back = Fokus regiona nazad
# Jedini red **bez tastera**: i razlog zašto ga nema jeste svoja rečenica.

# **Koraci prvog pokretanja**: naslov koraka i natpis dugmeta koje otvara panel
# koji korak imenuje.
onboarding.import-hosts.title = Uvezite hostove ili dodajte host
onboarding.import-hosts.button = Uvezi ili dodaj host…
onboarding.import-hosts.detail = Uvezite iz SSH konfiguracije, PuTTY-ja ili .mxtsessions izvoza.
onboarding.connect.title = Povežite se na host
onboarding.connect.button = Poveži se…
onboarding.connect.detail = Proverite upit za host ključ pre nego što verujete serveru.
onboarding.find-files.title = Pronađite udaljene fajlove
onboarding.find-files.button = Otvori SFTP
onboarding.find-files.detail = Pregledajte i prenesite fajlove u SFTP panelu.
onboarding.done = Gotovo
onboarding.skip-step = Preskoči
onboarding.do-not-show-again = Ne prikazuj ponovo

image-menu.save-as = Sačuvaj kao…
image-menu.open-with = Otvori sa…
image-menu.copy-png = Kopiraj PNG
image-menu.zoom = Uvećaj

# **Napomena** menija slike — traka stanja dok meni još nije prikazan i red
# koji kaže da je meni ugašen. Okvir je zasebna rečenica: engleski okvir oko
# srpskih natpisa je mešovita rečenica, a rečenica koju čovek čita je na
# jednom jeziku.
#
# Zamenjivi pisani je **Rust** oblik (`{names}`), a ne kućni (`{ $names }`):
# red je rečenica koju je `format!` napisao, bajt po bajt.
image-menu.note = izabrana slika — {names}
image-menu.off = akcije nad slikama su isključene (images.actions = none)

# Imena čvorova **pristupačnosti**. Čitač ekrana ih izgovara, pa su to rečenice
# kao i svaka druga — i jedino ime koje čitač ima za stvar na kojoj se nalazi.
#
# `a11y.close` piše zamenjivi u **Rust** obliku (`{name}`), a ne kućni
# (`{ $name }`): red je rečenica koju je `format!` drveta napisao, bajt po bajt.
a11y.menu-bar = Traka menija
a11y.toolbar = Alatna traka
a11y.sidebar = Bočna traka
a11y.quick-connect = Brzo povezivanje
a11y.host-filter = Filtriraj hostove
a11y.sessions = Sesije
a11y.connected = povezano
a11y.connection-connected = Povezano sa { $endpoint }
a11y.connection-failed = Povezivanje sa { $endpoint } nije uspelo
a11y.tag-filter = Filtriraj po oznaci { $tag }
a11y.tag-remove = Ukloni oznaku { $tag }
a11y.remote-path = Udaljena putanja
a11y.tunnels = Tuneli
a11y.macros = Makroi
a11y.tabs = Kartice
a11y.list = Lista
a11y.scroll-tabs-left = Skroluj kartice levo
a11y.scroll-tabs-right = Skroluj kartice desno
a11y.sheet-prev = Prethodno
a11y.sheet-next = Sledeće
a11y.close = Zatvori {name}
a11y.session = Sesija
a11y.tiles = Mreža
a11y.previous-page-of-tiles = Prethodna strana mreže
a11y.next-page-of-tiles = Sledeća strana mreže
a11y.home = Početna
a11y.start-local-terminal = Pokreni lokalni terminal
a11y.skip-first-run-steps = Preskoči korake prvog pokretanja
a11y.terminal = Terminal
a11y.categories = Kategorije
a11y.search-settings = Pretraži podešavanja
a11y.settings = Podešavanja
# Izbor boje.
a11y.colour-chip = Boja: { $label }
a11y.colour-hue = Nijansa
a11y.colour-square = Zasićenost i svetlina
a11y.colour-hex = Heksadecimalna vrednost boje
a11y.scroll-up = Skroluj gore
a11y.scroll-down = Skroluj dole
a11y.scroll = Pomak
a11y.regular-expression = Regularni izraz
a11y.case-sensitive = Razlikuje velika i mala slova
a11y.search-pattern = Obrazac pretrage
# Tri dugmad trake za pretragu. Ime kaže **koje** poklapanje dugme daje, jer
# je broj u traci (`2 od 12`) lista koju ona hodaju, a strelice ne kažu
# starije ili novije.
a11y.search-prev = Prethodno poklapanje
a11y.search-next = Sledeće poklapanje
a11y.search-close = Zatvori pretragu
a11y.sidebar-width = Širina bočne trake
a11y.pane-divider = Razdelnik panela
a11y.scrollback = Istorija
a11y.jump-to-the-bottom = Idi na kraj
a11y.menu = Meni
a11y.syntax-highlighting = Isticanje sintakse
a11y.previous-value = Prethodna vrednost
a11y.next-value = Sledeća vrednost
a11y.choose-value = Izaberi vrednost
a11y.buttons = Dugmad

# Dve rečenice same **mreže**: dugme *Izlaz* na traci mreže i polje za potvrdu
# pored pločice. Mreža ih crta, a stablo pristupačnosti ih imenuje, pa oba
# čitaju ove redove — jedna rečenica, dva čitača, a čitač čuje ono što je na
# ekranu.
#
# Zamenjivi je u **Rust** obliku (`{title}`), a ne kućni (`{ $title }`): red je
# rečenica koju je `format!` mreže napisao, bajt po bajt.
tile-view.exit = Izlaz
tile-view.check-label = Isključi "{title}" iz režima paralelnog izvršavanja

# **Pravilo množine** — kako ovaj jezik broji.
#
# Pravilo imenuje **red** koji broj uzima, a imena reda su *jedan*, *nekoliko*
# i *mnogo*. Pravilo je u katalogu jer množina jezika nije engleska: dva
# hosta u srpskom su *dva hosta*, a ne *dva hostova*.
plural.rule = one=1;few=2-4;many=5+

# Rečenice same **Početne kartice**. Broj hostova i izvor su vrednosti, a
# rečenice koje ih nose su šest redova — po jedan za svaku kategoriju množine
# i izvor koji stranica može reći. **Koji** red broj uzima jeste pravilo
# kataloga (`plural.rule`), a ne prozora.
home.start = Pokreni lokalni terminal
home.recent = Nedavne veze
home.title = Emuterra
home.subtitle = Bezbedne veze, sesije i prenosi fajlova na jednom mestu.
home.get-started = Započnite
home.new-session = Nova sesija
home.clear = Obriši
home.connect = Poveži
home.time-now = upravo sada
home.time-minutes = pre { $n } min
home.time-hours = pre { $n } h
home.time-days = pre { $n } dana
home.progress = ✓ završeno: { $n } od 3 koraka
home.recent-empty = Ovde će se prikazati veze koje otvorite.
home.no-hosts = Još nema hostova — bočna traka prikazuje hostove koje ste izabrali
home.hosts-one = { $n } host — dvokliknite jedan u bočnoj traci
home.hosts-few = { $n } hosta — dvokliknite jedan u bočnoj traci
home.hosts-many = { $n } hostova — dvokliknite jedan u bočnoj traci
home.hosts-one-from = { $n } host iz { $source } — dvokliknite jedan u bočnoj traci
home.hosts-few-from = { $n } hosta iz { $source } — dvokliknite jedan u bočnoj traci
home.hosts-many-from = { $n } hostova iz { $source } — dvokliknite jedan u bočnoj traci
home.hosts-one-closed = { $n } host
home.hosts-few-closed = { $n } hosta
home.hosts-many-closed = { $n } hostova
home.hosts-one-from-closed = { $n } host iz { $source }
home.hosts-few-from-closed = { $n } hosta iz { $source }
home.hosts-many-from-closed = { $n } hostova iz { $source }
home.show-hosts = Prikaži hostove
home.quick-connect = Brzo povezivanje…

# Podrazumevani tekst **reda za brzo povezivanje** — red u bočnoj traci, koji
# nije red Početne stranice.
quick-connect.enter-typed = Poveži se na { $text }

# The host's details.
host-details-dialog.title-for = Izmena sesije — { $host }
host-details-dialog.change-title = Promena lozinke
host-details-dialog.password = Lozinka
host-details-dialog.keys = Ključevi
host-details-dialog.identity = identitet
host-details-dialog.type = tip
host-details-dialog.fingerprint = otisak
host-details-dialog.note = napomena
host-details-dialog.agent = agent
host-details-dialog.unknown = nepoznato
host-details-dialog.holds-this-key = drži ovaj ključ
host-details-dialog.does-not-hold-this-key = ne drži ovaj ključ
host-details-dialog.not-asked = nije pitano
host-details-dialog.hide = Sakrij
host-details-dialog.show = Prikaži
host-details-dialog.forget = Zaboravi
host-details-dialog.rotate-key = Zameni ključ…
host-details-dialog.install-key = Instaliraj…
host-details-dialog.server-keys = Na serveru…
host-details-dialog.save-as-preset = Sačuvaj kao šablon…
host-details-dialog.new-password = Nova lozinka
host-details-dialog.again = Ponovo
host-details-dialog.saved = sačuvano
host-details-dialog.change-the-password-of = Promena lozinke za { $alias }
host-details-dialog.the-password-goes-into = Lozinka ide u { $store }.

# The per-session property sheet.
session-sheet.tab-basic = Osnovno
session-sheet.tab-advanced = Napredno
session-sheet.tab-terminal = Terminal
session-sheet.tab-keys = Prečice
session-sheet.group-basic = Veza i prijava
session-sheet.group-advanced = Opcije veze
session-sheet.group-terminal = Terminal
session-sheet.group-keys = Prečice za sve hostove
session-sheet.alias = Alias
session-sheet.hostname = Host
session-sheet.remember = Zapamti lozinku
session-sheet.identity-file = Fajl ključa
session-sheet.sftp-mode = Protokol za prenos fajlova
session-sheet.sftp-mode-auto = Automatski
session-sheet.sftp-mode-sftp = SFTP
session-sheet.sftp-mode-scp = SCP
session-sheet.host-key-checking = Provera ključa hosta
session-sheet.host-key-checking-inherit = Iz SSH konfiguracije ({ $word })
session-sheet.host-key-checking-ask = Pitaj
session-sheet.host-key-checking-accept-new = Prihvati nove
session-sheet.host-key-checking-yes = Da (strogo)
session-sheet.host-key-checking-no = Ne (nesigurno)
bookmark.strict-choice-invalid = `{ $word }` nije jedno od yes, no, accept-new, ask, inherit
session-sheet.startup-macro = Početni makro
session-sheet.startup-macro-none = Ništa
session-sheet.startup-macro-missing = Više ga nema na ovoj mašini.
session-sheet.startup-macro-help = Pokreće se sam kada se ovaj host poveže.
session-sheet.link-settings-terminal = Podešavanja › Terminal
session-sheet.link-keybindings = Prečice tastature (svi hostovi)…
session-sheet.no-bookmark = Ovaj host postoji samo u ssh konfiguraciji — uvezite ga da biste ga menjali.
session-sheet.copied-the-typed = Kopirana je lozinka koju ste otkucali — čuva je OK, ne kopiranje.
session-sheet.copied-the-saved = Kopirana je sačuvana lozinka; clipboard se čisti posle nekog vremena.
session-sheet.wrote = Zapisano u { $files }.
session-sheet.wrote-password = Lozinka je sačuvana u skladištu pristupnih podataka.
session-sheet.wrote-password-moved = Sačuvana je pod novom adresom; stara je još u skladištu.
session-sheet.not-a-port = { $value } nije port — port je broj od 1 do 65535
session-sheet.not-a-switch = { $value } nije prekidač — polja sa oznakom imaju samo true ili false
session-sheet.read-only = Ovaj red ne može da se menja ovde.
session-sheet.identity-private-used = Koristi se privatni ključ { $name }; .pub datoteka je javna polovina.
session-sheet.identity-is-public = Ovo je javni ključ (.pub). Izaberite datoteku privatnog ključa (isto ime bez .pub).
session-sheet.tags = Oznake
session-sheet.note = Beleška
session-sheet.add-tag = Dodaj oznaku…
session-sheet.tag-invalid = Oznake mogu da sadrže slova, brojeve, tačku, donju crtu ili crticu, najviše 32 znaka

# The host key.
host-key.unknown-title = Provera ključa hosta
host-key.changed-title = Provera promenjenog ključa hosta
host-key.changed-warning = Ključ koji server nudi ne odgovara zabeleženom.
host-key.authenticity = Autentičnost ovog hosta se ne može utvrditi.
host-key.replace = Zameni ključ
host-key.connect-anyway = Svejedno se poveži
host-key.key-type-bits = Tip ključa: { $algorithm } ({ $bits } bita).
host-key.key-type-unknown = Tip ključa: { $algorithm } (dužina nije poznata).
# The one instruction the changed-key panel asks the person to carry out.
host-key.verify = Proverite novi otisak sa administratorom servera pre zamene sačuvanog ključa.
# The two labels of the changed-key panel's fingerprint table.
host-key.saved-fingerprint = Sačuvani otisak
host-key.new-fingerprint = Novi otisak
# The strip's sentence after each copy.
host-key.copied-saved = Sačuvani otisak je kopiran u clipboard.
host-key.copied-new = Novi otisak je kopiran u clipboard.
host-key.recorded-bits = Zabeleženi ključ ima { $bits } bita.
host-key.recorded-length-unknown = Dužina zabeleženog ključa nije poznata.
host-key.offers = Ključ koji server sada nudi:
host-key.changed-explain = Neko bi mogao da presrećuje ovu vezu, ili je server ponovo instaliran.
# Where the recorded key lives — under Details.
host-key.recorded-in = Zabeleženo u { $file }, red { $line }.
host-key.fingerprint-label = Otisak
host-key.recorded-details = Zabeleženi ključ:
host-key.policy-ask = Pitajte pre nego što poverujete nepoznatom ključu; odbijte promenjeni.
host-key.policy-yes = Odbijte svaki ključ koji nije zabeležen.
host-key.policy-no = Povežite se bez obzira na ključ.
host-key.policy-accept-new = Poverujte novom hostu bez pitanja; odbijte promenjeni ključ.
host-key.policy-other = Politika za koju ovaj prozor nema reči.
host-key.not-a-question = Nije ovo pitanje o ključu hosta
host-key.not-a-question-body = Ovaj panel je pozvan da nacrta pitanje o ključu hosta, a dobio je nešto drugo, pa nema šta da prikaže. Povezivanje je odbijeno.

# The host manager. The **Hosts page**'s own title: the host list is a
# **tab** in the strip now, and the tab says the same word the page's title
# says.
hosts-page.title = Hostovi
host-manager.filter = Filter
host-manager.import = Uvezi…
host-manager.details = Detalji…
host-manager.new = Novi…
host-manager.keys-in-group = Ključevi u grupi…
# The checklist is an inline row of the manager's page, so its foot is the page's
# one foot and the manager's own buttons are off the screen while it is open. The
# sentence says that, and says the door.
host-manager.no-host-matches-filter = Nijedan host ne odgovara filtru.
host-manager.problems-one = { $count } red SSH konfiguracije se nije mogao pročitati — Alati → Dijagnostika SSH konfiguracije
host-manager.problems-few = { $count } reda SSH konfiguracije se nije moglo pročitati — Alati → Dijagnostika SSH konfiguracije
host-manager.problems-many = { $count } redova SSH konfiguracije se nije moglo pročitati — Alati → Dijagnostika SSH konfiguracije

# The one grouping by folder, shared by the host picker and the host manager.
host-groups.no-folder = Bez foldera

host-picker.title = Izbor hostova
host-picker.filter = Filter
host-picker.select-all = Izaberi sve
host-picker.select-none = Izaberi nijedan
host-picker.use = Upotrebi ove hostove

# The import wizards.
import-dialog.title = Uvoz iz drugog programa
import-program.putty = PuTTY
import-program.rdm = Remote Desktop Manager
import-program.securecrt = SecureCRT
import-program.csv = CSV fajl
import-program.emuterra = Emuterra izvoz
import-dialog.ssh-config-title = Uvoz iz SSH konfiguracije
import-dialog.title-from = Uvoz iz { $source }
import-dialog.filter = Filter
import-dialog.column = kolona { $role }
import-dialog.no-host-here-that-is = Nema ovde hosta koji već nije uvezen.
import-dialog.skipped = Preskočeno { $name }: { $reason }.
import-dialog.import = Uvezi
import-dialog.select-all-in-group = Izaberi sve u grupi
import-dialog.apply-mapping = Primeni mapiranje
import-dialog.the-hosts-of-another-program = Hostovi drugog programa: PuTTY, Remote Desktop Manager, SecureCRT ili CSV fajl.
import-dialog.program = Program
import-dialog.path = Putanja
import-dialog.load = Učitaj

# The keyboard-interactive prompt.
kbdint-dialog.title-for = Odgovor na pitanje hosta { $host }
kbdint-dialog.server = Server
kbdint-dialog.use-saved = Koristi sačuvanu lozinku
kbdint-dialog.send = Pošalji
kbdint-dialog.not-a-question = Nije ovo pitanje sa tastature
kbdint-dialog.not-a-question-body = Ovaj panel je pozvan da nacrta pitanje sa tastature, a dobio je nešto drugo, pa nema šta da prikaže. Povezivanje je odbijeno.

# The folder's keys, one host at a time.
key-batch-dialog.title = Zamena ključeva u ovoj fascikli
key-batch-dialog.made-by-the-first-run = — napravljen prvim pokretanjem
key-batch-dialog.each-host-runs-only-when = Ništa se ne pokreće samo: Pokreni radi na označenom hostu ili na sledećem koji nije urađen, jedan po jedan.
key-batch-dialog.no-host-is-directly-in = Nema hosta pravo u ovoj fascikli.
key-batch-dialog.step = korak { $number } ({ $step }): { $detail }; { $server }; { $files }
key-batch-dialog.run-button = Pokreni
key-batch-dialog.col-host = Host
key-batch-dialog.col-state = Stanje
key-batch-dialog.col-action = Radnja

# The key generator.
keygen-dialog.title = Novi ključ
keygen-dialog.kind = Vrsta
keygen-dialog.kind-not-the-schema-s = Vrsta ključa nije iz šeme: { $why }.
keygen-dialog.comment = Komentar
keygen-dialog.passphrase = Lozinka (fraza)
keygen-dialog.confirm-passphrase = Potvrda lozinke
keygen-dialog.file = Fajl
keygen-dialog.generate = Napravi

# The clipboard panel.
osc52.title = Mehanička traka
osc52.title-for = Dozvoliti upis u clipboard?
osc52.text-label = Tekst

# The passphrase prompt. The title names the goal and its subject and is
# deliberately **not** the password panel's sentence: in Serbian the two were both
# „Potrebna je lozinka“, so the title bar could not tell a host's password from a
# key's passphrase. The heading is the key's own state, because the body must not
# repeat the title bar.
passphrase-dialog.title = Otključavanje ključa lozinkom (frazom)
passphrase-dialog.label = Lozinka (fraza)
passphrase-dialog.remember = Zapamti lozinku
passphrase-dialog.not-a-passphrase-question = Nije ovo pitanje o lozinki
passphrase-dialog.not-a-passphrase-question-body = Ovaj panel je pozvan da nacrta pitanje o lozinki, a dobio je nešto drugo, pa nema šta da prikaže. Povezivanje je odbijeno.

# The password prompt. The host, the port and the user are the body's heading; the
# title says what the panel is for.
password-dialog.title = Povezivanje lozinkom
password-dialog.label = Lozinka
password-dialog.wrong-password = Pogrešna lozinka.
passphrase-dialog.wrong-passphrase = Pogrešna lozinka (fraza).
password-dialog.remember = Zapamti lozinku
password-dialog.host-key-warning = Ključ ovog hosta je potvrđen u ovoj sesiji, pa se lozinka čuva samo za ovu sesiju i ne smešta nikde.
password-dialog.not-a-password-question = Nije ovo pitanje o lozinki
password-dialog.not-a-password-question-body = Ovaj panel je pozvan da nacrta pitanje o lozinki, a dobio je nešto drugo, pa nema šta da prikaže. Povezivanje je odbijeno.

# The secret a program over the socket asks for.
secret-dialog.title = Program traži tajnu
secret-dialog.label = Tajna
secret-dialog.repeat = Ponovljena tajna
secret-dialog.answer = Odgovori
secret-dialog.not-a-secret-question = Nije ovo pitanje o tajni
secret-dialog.not-a-secret-question-body = Ovaj panel je pozvan da nacrta pitanje o tajni, a dobio je nešto drugo, pa nema šta da prikaže. Pitanje je odbijeno.

# The MCP confirmation panel.
ai-confirm.title = Potvrda teksta AI alata
ai-confirm.title-request = Potvrda zahteva AI alata
ai-confirm.heading = AI alat želi da kuca u sesiju
ai-confirm.heading-request = AI alat traži da koristi ovaj prozor
ai-confirm.tool = Alat
ai-confirm.host = Host
ai-confirm.reason = Pravilo
ai-confirm.local = lokalna mašina
ai-confirm.exact = Tačan tekst
ai-confirm.request = Zahtev
ai-confirm.nothing-sent = Ništa još nije poslato.
ai-confirm.allow = Dozvoli
ai-confirm.allow-session = Dozvoli dok je povezan
ai-confirm.allow-always = Uvek na ovom hostu
ai-confirm.remember = Pamti kao
ai-confirm.remember-tool = { $tool }, svaka sesija na ovom hostu
ai-confirm.refuse = Odbij
ai-confirm.too-long = Zahtev je predugačak da bi bio prikazan za odobrenje.
mcp-activity.title = Aktivnost AI agenta
mcp-activity.empty = Još nema poziva AI agenta.
mcp-activity.close = Zatvori
mcp-activity.outcome-allowed = dozvoljeno
mcp-activity.outcome-refused = odbijeno
mcp-activity.outcome-error = greška
mcp-activity.no-target = ovaj prozor
mcp-activity.detail = { $target } · { $outcome }
mcp-activity.with-text = { $head } — { $text }
mcp-activity.with-note = { $head } · { $note }

# The paste panel.
paste-dialog.title = Lepljenje sadržaja ostave
paste-dialog.paste = Zalepi
paste-dialog.paste-without-the-newlines = Zalepi bez novih redova
paste-dialog.check.homograph = Reč iz dva pisma
paste-dialog.check.pipe-to-shell = Prosleđeno shellu
paste-dialog.check.invisible = Nevidljivi znak
paste-dialog.check.redirect-profile = Upis u profilnu datoteku
paste-dialog.check.unpack-to-root = Raspakovano preko korena
paste-dialog.check.newline = Više redova
paste-dialog.larger-than-the-warning = Ovaj umetak je veći od upozorenja od { $warning_kb } KB.
# Panel je odgovoren, ali je sesija za koju je umetak tražen međuvremenu
# zatvorena (kritika B2): ništa se ne kuca, i traka to kaže.
paste-dialog.session-gone = Sesija za koju je ovaj umetak tražen je zatvorena — ništa nije nalepljeno.

# The presets.
preset-dialog.save-title = Čuvanje kao šablon
preset-dialog.save-title-for = Čuvanje kao šablon — { $alias }
preset-dialog.new-title = Novi host
preset-dialog.the-preset-carries-the-session = Šablon nosi podešavanja sesije: način prijave, a ne host.
preset-dialog.none-saved-yet = — (još nijedan nije sačuvan)
preset-dialog.name = Ime
preset-dialog.host = Host
preset-dialog.user = Korisnik
preset-dialog.port = Port
preset-dialog.preset = Šablon

# The key rotation.
rotate-dialog.title = Zamena ključa
rotate-dialog.install-title = Instaliranje ključa
rotate-dialog.install-title-for = Instaliranje ključa na hostu { $host }
rotate-dialog.title-for = Zamena ključa na hostu { $host }
rotate-dialog.install-description = { $host } koristi lozinku. Ključ se dodaje na host i proverava pre nego što host počne da ga koristi.
rotate-dialog.install-new-key = Novi ključ za ovaj host (podrazumevano)
rotate-dialog.install-folder-key = Ključ fascikle: { $folder }
rotate-dialog.install-existing-key = Postojeći fajl ključa…
rotate-dialog.install-existing-file = postojeći fajl privatnog ključa koji izaberete
rotate-dialog.path = Putanja
rotate-dialog.install-key-help = Fajl koji će biti napravljen ili korišćen: { $file }.
rotate-dialog.the-old-key-is-removed-only-after = Stari ključ se uklanja tek kada se novi autentifikovao
rotate-dialog.the-host-is-pointed-at-the-new-key = Host se preusmerava na novi ključ tek kada se ovaj autentifikovao; lozinka ostaje važeća
rotate-dialog.done = Gotovo
rotate-dialog.the-new-key-is = Novi ključ je { $identity } ({ $origin })
rotate-dialog.the-old-key-was-retired-to = Stari ključ je povučen u { $retired }
rotate-dialog.the-old-key-was-kept = Stari ključ je zadržan: { $users } ga još koristi
rotate-dialog.the-old-key-was-kept-config = Stari ključ je zadržan: SSH konfiguracija ga navodi ({ $places })
rotate-dialog.the-old-key-was-kept-default = Stari ključ je zadržan: ima podrazumevano ime, pa ga koristi svaki host bez IdentityFile
rotate-dialog.the-old-key-was-kept-folder = Stari ključ je zadržan: to je izabrani ključ fascikle { $folders }
rotate-dialog.the-old-key-was-kept-unread = Stari ključ je zadržan: ne može se proveriti ko ga još koristi ({ $problem })
rotate-dialog.failed = Nije uspelo
rotate-dialog.the-run-stopped-at-step = Izvršavanje se zaustavilo na koraku { $number } ({ $step }): { $detail }
rotate-dialog.the-server = Fajl authorized_keys na serveru sadrži { $server }
rotate-dialog.the-files = Fajlovi: { $files }
rotate-dialog.step-name-generate = pravljenje
rotate-dialog.step-name-append = dodavanje
rotate-dialog.step-name-verify = provera
rotate-dialog.step-name-remove-old = uklanjanje starog ključa
rotate-dialog.step-name-point-at = prebacivanje hosta
rotate-dialog.server-unknown = Fajl authorized_keys na serveru nije pročitan
rotate-dialog.server-neither = Fajl authorized_keys na serveru ne sadrži nijedan od dva ključa
rotate-dialog.server-old-only = samo stari ključ
rotate-dialog.server-both = i stari i novi ključ
rotate-dialog.server-new-only = samo novi ključ
rotate-dialog.server-new-and-password = novi ključ, a lozinka i dalje važi
rotate-dialog.files-untouched = ništa nije upisano
rotate-dialog.files-new-written = novi privatni ključ je upisan; stari je gde je i bio
rotate-dialog.files-old-retired = novi privatni ključ je upisan, a stari preimenovan
rotate-dialog.origin-generated = napravljen
rotate-dialog.origin-reused = ponovo upotrebljen
rotate-dialog.origin-chosen = izabran
rotate-dialog.note-key-ready = { $whose }, { $origin }: { $path } ({ $fingerprint })
rotate-dialog.note-whose-folder = ključ fascikle { $folder }
rotate-dialog.note-whose-chosen = izabrani ključ
rotate-dialog.note-whose-own = ključ samog hosta
rotate-dialog.note-key-already-there = novi ključ je već bio na serveru
rotate-dialog.note-key-added = novi ključ je dodat u authorized_keys na serveru
rotate-dialog.note-key-authenticated = novi ključ se autentifikovao na drugoj vezi
rotate-dialog.note-kept-without-bookmark = host ne može da se prebaci na novi ključ, pa je stari zadržan
rotate-dialog.note-old-not-on-server = starog ključa nije bilo na serveru
rotate-dialog.note-old-removed = stari ključ je uklonjen iz authorized_keys na serveru
rotate-dialog.note-old-to-be-kept = trebalo je zadržati stari ključ
rotate-dialog.note-no-old-key = nema starog ključa za uklanjanje; lozinka i dalje važi
rotate-dialog.note-no-bookmark-named = nije naveden obeleživač, pa host nije prebačen na novi ključ
rotate-dialog.note-host-uses = host sada koristi { $path }
rotate-dialog.note-no-key-to-replace = host nema privatni ključ za zamenu; host sa lozinkom dobija prvi ključ instalacijom (emt key install { $host }, ili Instaliraj ključ…)
rotate-dialog.note-old-unreadable = ključ koji se menja ne može da se pročita, pa njegov red na serveru ne može da se prepozna: { $problem }
rotate-dialog.note-host-has-key = host već ima privatni ključ ({ $path }); ključ se menja rotacijom, a ne instalacijom: emt key rotate { $host }, ili Zameni ključ…
rotate-dialog.note-chosen-in-use = { $path } je ključ koji host već koristi; izaberite drugi ključ, ili `group` / `host` za novi
rotate-dialog.note-chosen-missing = izabrani ključ { $path } ne postoji
rotate-dialog.note-public-unreadable = javni deo ključa { $path } ne može da se pročita ni izvede: { $problem }
rotate-dialog.note-no-public-line = { $path } nema red za authorized_keys
rotate-dialog.note-unreachable = server nije dostupan: { $problem }
rotate-dialog.note-not-authenticated = novi ključ se nije autentifikovao: { $problem }
rotate-dialog.note-read-failed = authorized_keys na serveru nije mogao da se pročita: { $problem }
rotate-dialog.note-read-exit = authorized_keys na serveru nije mogao da se pročita: komanda je izašla sa { $status }: { $stderr }
rotate-dialog.note-write-failed = authorized_keys na serveru nije mogao da se upiše: { $problem }
rotate-dialog.note-write-exit = authorized_keys na serveru nije mogao da se upiše: komanda je izašla sa { $status }: { $stderr }
rotate-dialog.install-new-file = { $host }_{ $type }_{ $date } u ~/.ssh
rotate-dialog.key = Ključ
rotate-dialog.key-help = Grupa, host ili fajl ključa. Prazno koristi podrazumevano.
rotate-dialog.current-key = Trenutni ključ
rotate-dialog.host-label = Host
rotate-dialog.folder-label = Fascikla
rotate-dialog.host-line = { $name } ({ $alias })
rotate-dialog.browse = Pretraži…
rotate-dialog.step-1 = 1. Generiše se novi ključ (ili se koristi fajl ključa koji ste izabrali).
rotate-dialog.step-2 = 2. Novi javni ključ se dodaje na server.
rotate-dialog.step-2-install = 2. Javni ključ se dodaje na server.
rotate-dialog.step-3 = 3. Probna prijava samo novim ključem mora da uspe.
rotate-dialog.step-4 = 4. Tek tada se stari ključ uklanja, a host se usmerava na novi.
rotate-dialog.step-4-install = 4. Zatim se host usmerava na ključ; lozinka ostaje važeća.
rotate-dialog.picked-private = Koristi se privatni ključ pored njega: { $path }
rotate-dialog.pub-without-private = Pored { $path } nema privatnog ključa.
rotate-dialog.not-a-key = { $path } nije fajl privatnog ključa.
rotate-dialog.no-picker = Na ovoj mašini nema birača fajlova — upišite putanju ključa u polje.
rotate-dialog.default-own = novi ključ samog hosta ({ $host }_{ $type }_{ $date })
rotate-dialog.default-folder = generisani ključ fascikle { $folder }
rotate-dialog.default-file = fajl ključa { $file }
rotate-dialog.by-default-the-host-gets = Podrazumevano host dobija { $target }
rotate-dialog.install = Instaliraj
rotate-dialog.rotate = Zameni

# The settings page.
settings-page.default-label = Podrazumevano: { $default }
settings-page.list-more = +još { $count } stavki, kliknite da izmenite
settings-page.font-default = Podrazumevano ({ $face })
settings-page.font-not-installed = { $name } (nije instaliran)
settings-page.reset = Vrati
settings-page.search-placeholder = Pretraži podešavanja
settings-page.clamped-max = { $used } je gornja granica
settings-page.clamped-min = { $used } je donja granica
settings-page.number-range = Broj, od { $min } do { $max }
settings-page.number-min = Broj, { $min } ili veći
settings-page.number-max = Broj, { $max } ili manji
settings-page.number-any = Broj
settings-page.foot-changed = Izmenjeno: { $changed }
settings-page.capturing = pritisni prečicu za { $label } — Esc otkazuje
settings-page.captured = { $label } = { $sequence } — pritisni Enter da sačuvaš
settings-page.capture-refused = nije zabeleženo: { $why }
settings-page.unit-ms = ms
settings-page.unit-px = px
settings-page.unit-s = s
settings-page.unit-kb = KB
settings-page.unit-mb = MB

# Izbor boje.
colour-picker.title = Izbor boje — { $label }
colour-picker.opened = Izbor boje — { $label }
colour-picker.inherit-theme = Koristi boju teme
colour-picker.inherit-palette = Koristi boju palete
colour-picker.inherit-default = Koristi podrazumevanu boju
colour-picker.invalid-hex = nije boja — napiši #rgb ili #rrggbb
settings-page.unit-bytes = bajtova
settings-page.unit-lines = linija
settings-page.unit-pt = pt
settings-page.unit-hz = Hz
settings-page.unit-h = h
settings-page.unit-bps = B/s
settings-page.unit-em = em
settings-page.search-clear = Obriši pretragu
settings-page.keybindings-link = Izmeni prečice u dijalogu prečica…
settings-page.help-disclosure = Pomoć
settings-page.category-general = Opšte
settings-page.category-appearance = Izgled
settings-page.category-terminal = Terminal
settings-page.category-mouse = Miš i klipbord
settings-page.category-keyboard = Tastatura
settings-page.category-shell = Shell i sesije
settings-page.category-ssh = SSH
settings-page.category-transfer = Prenos fajlova
settings-page.category-tunnels = Tuneli
settings-page.category-ai = AI
settings-page.category-search = Pretraga i filter
settings-page.category-advanced = Napredno
settings-page.about-build = Ovo izdanje
settings-page.about-as-configured = Kako je ovaj prozor podešen
settings-page.about-version = Verzija
settings-page.about-settings = Fajl podešavanja
settings-page.about-ssh-config = SSH konfiguracija
settings-page.about-bookmarks = Oznake
settings-page.about-logs = Zapisi
settings-page.about-crash-files = Fajlovi padova
settings-page.about-telemetry = Telemetrija
settings-page.about-notices = Obaveštenja i licence
settings-page.about-command-line = Komandna linija
settings-page.about-command-line-value = emt config čita i piše svaki ključ u ovom fajlu.
settings-page.about-theme = Tema
settings-page.about-terminal-font = Font terminala
settings-page.about-interface-font = Font interfejsa
settings-page.tab-title = Podešavanja

settings-page.group-general-startup = Pokretanje
settings-page.group-general-updates = Ažuriranja
settings-page.group-general-privacy = Dnevnici i privatnost
settings-page.group-appearance-theme = Tema
settings-page.group-appearance-interface = Interfejs
settings-page.group-appearance-motion = Animacije
settings-page.group-appearance-sidebar = Bočna traka i stablo
settings-page.group-appearance-chrome-colours = Boje prozora
settings-page.group-terminal-text = Tekst
settings-page.preview = Pregled
settings-page.group-terminal-rendering = Prikaz teksta
settings-page.group-terminal-cursor = Kursor
settings-page.group-terminal-colours = Boje
settings-page.group-terminal-syntax = Isticanje sintakse
settings-page.group-terminal-scrollback = Istorija
settings-page.group-terminal-bell = Zvono
settings-page.group-terminal-behaviour = Ponašanje
settings-page.group-mouse-selection = Selekcija
settings-page.group-mouse-mouse = Miš
settings-page.group-mouse-clipboard = Klipbord
settings-page.group-mouse-links = Linkovi
settings-page.group-keyboard-terminal-shortcuts = Prečice terminala
settings-page.group-keyboard-window-shortcuts = Prečice prozora
settings-page.group-keyboard-files-shortcuts = Prečice za fajlove
settings-page.group-keyboard-behaviour = Ponašanje
settings-page.group-shell-shell = Shell (ljuska)
settings-page.group-shell-bookmarks = Obeleživači
settings-page.group-shell-macros = Makroi
settings-page.group-shell-serial = Serijski portovi
settings-page.group-shell-parallel = Paralelno izvršavanje
settings-page.group-shell-export = Izvoz
settings-page.group-ssh-connection = Veza
settings-page.group-ssh-authentication = Autentikacija
settings-page.group-ssh-compatibility = Kompatibilnost
settings-page.group-ssh-credentials = Kredencijali
settings-page.group-ssh-security = Bezbednost
settings-page.group-transfer-browser = Pregled fajlova
settings-page.group-transfer-queue = Red
settings-page.group-transfer-performance = Performanse
settings-page.group-transfer-reliability = Pouzdanost
settings-page.group-transfer-verify = Provera
settings-page.group-tunnels-tunnels = Tuneli
settings-page.group-tunnels-reconnect = Ponovno povezivanje
settings-page.group-ai-profile = Profil
settings-page.group-ai-budget = Budžet
settings-page.group-ai-retry = Ponovni pokušaji
settings-page.group-ai-mcp = MCP
settings-page.group-search-search = Pretraga
settings-page.group-search-filter = Filter
settings-page.group-advanced-rendering = Iscrtavanje
settings-page.group-advanced-limits = Ograničenja
settings-page.group-advanced-metrics = Mere interfejsa
settings-page.group-advanced-cli = CLI
settings-page.group-advanced-images = Slike

# The syntax editor.
syntax-editor.title-for = Izmena definicije sintakse — { $slot }
syntax-editor.slot = Slot "{ $slot }" — fajl je { $file }
syntax-editor.definition = Definicija
syntax-editor.name = Ime
syntax-editor.matchers = Poklapanja
syntax-editor.regular-expressions = Regularni izrazi
syntax-editor.case-sensitive = Razlikuje velika i mala slova
syntax-editor.file = Fajl
syntax-editor.fill-with-samples = Popuni primerima
# The **sections** of the editor: one selector, three local sections, every
# field reachable.
syntax-editor.section = Sekcija
syntax-editor.tab-general = Opšte
syntax-editor.tab-rules = Pravila
syntax-editor.tab-colours = Boje

# The transfer queue's panel.
transfer-queue.files = Fajlovi
files.dragged = "{ $name }" je na putu ka drugom panelu.
files.opened = "{ $path }" je otvoren.
files.open-failed = "{ $path }" se nije mogao otvoriti: { $reason }
transfer-queue.skipped = Odredište je već postojalo i prenos je preskočen.
# Red je pitao, a sesija za koju je plan bio zakazan zatvorena je pre odgovora
# (kritika B2): red je poništen i nijedan drugi host ne pokreće svoj pogon.
transfer-queue.session-gone = Sesija za koju je ovaj prenos bio zakazan je zatvorena — red je poništen.
transfer-queue.retry-session-gone = Sesija hosta { $host } je zatvorena — ništa nije poslato.
transfer-queue.retry-unavailable = { $name } ne može da se ponovi — dodajte ga ponovo u red.
transfer-queue.overwrite = Prepisati
transfer-queue.skip = Preskočiti
transfer-queue.rename = Preimenovati
transfer-queue.transfers = Prenosi
transfer-queue.column-name = Ime
transfer-queue.column-size = Veličina
transfer-queue.column-modified = Izmenjeno
transfer-queue.column-type = Tip
transfer-queue.sort-ascending = rastuće
transfer-queue.sort-descending = opadajuće
transfer-queue.sorted-by = sortirano po { $column }, { $direction }
transfer-queue.local-label = Lokalno
transfer-queue.remote-label = Udaljeno
transfer-queue.copy = Kopiraj (F5)
transfer-queue.move = Premesti (F6)
transfer-queue.pause = Pauziraj
transfer-queue.resume = Nastavi
transfer-queue.cancel-all = Otkaži sve
# Red zaustavlja **izabrani** prenos, i reč to kaže: pored *Otkaži sve* samo
# *Otkaži* je pitanje koje je koje.
transfer-queue.cancel-selected = Otkaži izabrani
# Neuspešni red svoj **Pokušaj**: prenos se ponavlja, sa fajlom kojeg je
# prethodno premestio i pravilom sukoba koji nose podešavanja.
transfer-queue.retry = Pokušaj

# The vault. The title says the goal and its subject and works for both shapes of
# the panel — `vault-dialog.new-vault` and `vault-dialog.locked` say which one it
# is; the field's own label stays `vault-dialog.label-master`.
vault-dialog.title = Unos glavne lozinke sefa
vault-dialog.new-vault = Novi sef
vault-dialog.locked = Sef je zaključan
vault-dialog.label-master = Glavna lozinka
vault-dialog.label-repeat = Ponovljena glavna lozinka
vault-dialog.remember = Zapamti na ovom računaru
vault-dialog.remember-note = Svaki program koji radi pod vašim nalogom na ovom računaru tada može da otvori sef bez glavne lozinke.
vault-dialog.remember-unavailable = Glavna lozinka ne može da se zapamti ovde: OS keyring nije dostupan ({ $reason }).
vault-dialog.remembered-refused = Zapamćena glavna lozinka nije mogla da se otvori na ovom računaru (sačuvao ju je drugi korisnik ili računar, ili je fajl izmenjen), pa je zaboravljena.
vault-dialog.remembered-wrong = Zapamćena glavna lozinka više ne otvara ovaj sef (glavna lozinka je promenjena), pa je zaboravljena.
vault-dialog.reason-read = Da bi pročitao sačuvanu lozinku za { $what }, Emuterra mora da otvori sef jer nije pokrenut sistemski privezak za ključeve.
vault-dialog.reason-save = Da bi sačuvao lozinku za { $what }, Emuterra mora da koristi sef jer nije pokrenut sistemski privezak za ključeve.
vault-dialog.reason-read-secret = Da bi pročitao sačuvanu tajnu { $what }, Emuterra mora da otvori sef jer nije pokrenut sistemski privezak za ključeve.
vault-dialog.reason-save-secret = Da bi sačuvao tajnu { $what }, Emuterra mora da koristi sef jer nije pokrenut sistemski privezak za ključeve.
vault-dialog.not-a-vault-question = Nije ovo pitanje o sefu
vault-dialog.not-a-vault-question-body = Ovaj panel je pozvan da nacrta pitanje o sefu, a dobio je nešto drugo, pa nema šta da prikaže. Sef nije otključan.
vault.delete = Obriši

# The paralelni dijalog (faza 7, zadatak 23).
parallel-dialog.title = Komanda na hostovima
parallel-dialog.nothing-to-run = Unesite servere na kojima se komanda izvršava.
parallel-dialog.title-for-one = { $count } hosta
parallel-dialog.title-for-few = { $count } hosta
parallel-dialog.title-for-many = { $count } hostova
parallel-dialog.hosts = Hostovi
parallel-dialog.choose = Izaberi…
parallel-dialog.command = Komanda
parallel-dialog.parallel = Koliko hostova odjednom
parallel-dialog.timeout = Vremensko ograničenje
parallel-dialog.kill-on-failure = Zaustavi ostale ako jedan padne
parallel-dialog.preview-heading = Hostovi na kojima će raditi
parallel-dialog.results-title = Pokretanje
parallel-dialog.detail-title = Ceo izlaz
parallel-dialog.running = Pokretanje je u toku.
parallel-dialog.cancel-run = Otkaži pokretanje
parallel-dialog.retry = Ponovi neuspele redove
button-run = Pokreni
parallel-dialog.confirm-one = Ovo će se pokrenuti na { $hosts } hostu — pritisnite Pokreni ponovo da nastavite
parallel-dialog.confirm-few = Ovo će se pokrenuti na { $hosts } hosta — pritisnite Pokreni ponovo da nastavite
parallel-dialog.confirm-many = Ovo će se pokrenuti na { $hosts } hostova — pritisnite Pokreni ponovo da nastavite
parallel-dialog.mode = Prikaz
parallel-dialog.mode-table = Tabela
parallel-dialog.mode-stream = Strim
parallel-dialog.mode-unified = Jedinstveno
parallel-dialog.hosts-hint = Jedan alias po razmaku (web-1 db-1), ili upit: group:PROD user:deploy.
parallel-dialog.hosts-comma-hint = Razdvojite aliase razmacima — zarez nije razdelilac
parallel-dialog.refusal-unknown = { $names } nisu hostovi
parallel-dialog.refusal-unknown-one = { $name } nije host
parallel-dialog.refusal-empty = Nijedan host ne odgovara izboru.
parallel-dialog.refusal-too-many-one = Izbor pokriva { $count } host, a najviše je { $max }.
parallel-dialog.refusal-too-many-few = Izbor pokriva { $count } hosta, a najviše je { $max }.
parallel-dialog.refusal-too-many-many = Izbor pokriva { $count } hostova, a najviše je { $max }.

# The scrollback search.
search.still-searching = pretraga još traje: pronađeno { $n } od { $m } za "{ $needle }"

# The updater's panel.
update.title = Provera ažuriranja
update.server = Server ažuriranja
update.no-server = nije podešen
update.channel = Kanal
update.automatic = Automatska provera
update.on = uključeno
update.off = isključeno
update.available = Verzija { $version } je dostupna.
update.nothing-new = Nema novije verzije za instalaciju.
update.not-configured = Ažuriranja nisu podešena — postavite update.url na server za ažuriranje.
update.checking = Proveravam ažuriranja…
update.cannot-check = Ne mogu da proverim ažuriranja: { $why }
update.up-to-date = Imate najnoviju verziju.
update.staged = Verzija { $version } čeka sledeći pokretanje.
update.test-key = Ova verzija nosi objavljeni testni ključ, pa se ništa ne može instalirati.
update.install = Instaliraj…
update.confirm-title = Instalirati ažuriranje?
update.confirm-body = Verzija { $version } bi bila instalirana pri sledećem pokretanju.
update.confirm-button = Instaliraj
update.refused-test-key = Ova verzija nosi objavljeni testni ključ, pa se ništa ne može instalirati.
update.refused-in-the-window = Instalaciju radi "emt update install".

# The licences panel.
licences.title = Licence
licences.path-label = Fajl sa obaveštenjima
folder-key-dialog.key-label = Ključ
folder-key-dialog.value-none = nema svoj, hostovi prate globalno podešavanje ključa
folder-key-dialog.value-generate = pravi sopstveni ključ
key-batch-dialog.folder-label = Fascikla
key-batch-dialog.key-label = Ključ
host-key.host-label = Host
licences.count = { $crates } kredova, { $assets } resursa
licences.missing = Fajl sa obaveštenjima nije nađen pored programa.

# The tunnels panel.
tunnels.no-driver = Tuneli ovog prozora traže drajver — program postavlja SSH drajver.
tunnels.queue-full = Radnik tunela je zauzet. Naredbi nije poslato: { $count }. Pokušajte ponovo za trenutak.

# The serial console in the window.
serial.section = Serijski
serial.disconnected = Serijski port { $port } je odvezen.
serial.disconnected-reason = Serijski port { $port } je odvezen: { $reason }
serial.open-failed = Serijski port { $port } nije mogao da se otvori: { $reason }
serial.unknown-device = Nema serijskog uređaja sa imenom { $device }.
serial.device-back = Uređaj { $port } je ponovo tu.
serial.device-back-note = uređaj { $port } je ponovo tu
serial.reconnect-failed = Uređaj { $port } nije mogao ponovo da se otvori: { $reason }
serial.log-failed = Dnevnik uređaja { $port } nije mogao da se otvori: { $reason }
serial.log-stopped = Dnevnik uređaja { $port } je prestao: { $reason }
serial.backlog = Serijski port { $port } ne prihvata izlaz: čeka { $bytes } bajtova.

# The tunnels' form and the two questions the panel asks.
tunnel-form.title = Novi tunel
tunnel-form.kind = Vrsta
tunnel-form.name = Naziv
tunnel-form.session = Host
tunnel-form.bind = Adresa
tunnel-form.port = Port
tunnel-form.target-host = Ciljni host
tunnel-form.target-port = Ciljni port
tunnel-form.autostart = Pokreni ga sa sesijom
tunnel-form.kind-local = Lokalni (-L)
tunnel-form.kind-remote = Udaljeni (-R)
tunnel-form.kind-dynamic = SOCKS5 proksi (-D)
tunnel-form.add = Dodaj
tunnel-form.save = Sačuvaj
tunnel-form.edit-title = Izmena tunela
tunnel-form.delete-title = Obrisati tunel { $name }?
tunnel-form.delete = Obriši
tunnel-form.delete-text = Biće uklonjen iz fajla tunela.
tunnel-form.delete-running = Tunel je pokrenut. Biće zaustavljen i uklonjen iz fajla tunela.
tunnel-form.restart-title = Ponovo pokrenuti ovaj tunel?
tunnel-form.restart = Pokreni ponovo
tunnel-form.restart-text = Tunel "{ $name }" je pokrenut. Biće ponovo pokrenut sa novim podešavanjima.
tunnel-form.cancel = Otkaži
tunnel-form.expose-title = Izložiti tunel { $name } mreži?
tunnel-form.expose-confirm = Izloži ga
tunnel-form.conflict-title = Taj port je zauzet
tunnel-form.conflict = Port { $port } na { $bind } je već zauzet.
tunnel-form.change-port = Koristi port { $port }
tunnel-form.pick-free = Izaberi slobodan port
tunnel-form.no-name = Tunel treba da ima naziv.
tunnel-form.no-session = Tunel treba da ima host na kojem se vozi.
tunnel-form.no-port = Tunel treba da ima port.
tunnel-form.bad-port = "{ $port }" nije port.
tunnel-form.zero-port = Tunel treba da ima svoj port.
tunnel-form.no-target = Tunel treba da ima adresu na koju ide saobraćaj.
tunnel-form.no-target-port = Tunel treba da ima port na koji ide saobraćaj.
tunnels.added = Tunel "{ $name }" je dodat.
tunnels.saved = Tunel "{ $name }" je sačuvan.
tunnels.deleted = Tunel "{ $name }" je obrisan.
tunnels.not-stored = Tunel "{ $name }" nije u fajlu tunela (vezan je za oznaku), pa se ovde ne može menjati.
tunnels.name-taken = Tunel "{ $name }" već postoji.
tunnels.not-added = Tunel nije dodat: { $reason }
tunnels.no-store = Ovaj prozor ne može da piše fajl tunela — program postavlja skladište.
tunnels.stored-not-read = Fajl tunela nije mogao da se pročita: { $reason }
tunnels.stored-not-loaded = Sačuvani tunel "{ $name }" nije mogao da se učita: { $reason }

# Redosled redova u panelu tunela: **premeštanje** i **tuneli
# oznake** koji se pokreću sa svojom sesijom.
tunnels.moved = Tunel "{ $name }" je premešten.
tunnels.not-moved = Tunel je već na kraju liste.
tunnels.order-not-saved = Redosled tunela nije sačuvan: { $reason }
tunnels.autostart-started = Tuneli oznake "{ $name }" su pokrenuti sa sesijom.
tunnels.autostart-failed = Tunel "{ $name }" oznake nije pokrenut: { $reason }

# The macro recorder's name panel.
macro-dialog.title = Snimanje makra
macro-dialog.name = Naziv
macro-dialog.name-help = Izaberite kratko ime za sačuvani makro.
macro-dialog.record = Snimi
macro-dialog.edit-title = Izmena imena makra

# The **macros panel**'s four actions — the sidebar's own row of buttons.
macro-panel.record = Snimi
macro-panel.stop = Zaustavi
macro-panel.play = Pusti
macro-panel.delete = Obriši
macro-steps.title = Koraci makroa
macro-steps.steps = Koraci
macro-steps.value = Sadržaj koraka
macro-steps.ms = Pauza ili vremensko ograničenje
macro-steps.up = Pomeri gore
macro-steps.down = Pomeri dole
macro-steps.delete = Obriši korak
macro-steps.record-key = Snimi taster
macro-steps.key-picker = Taster
macro-steps.key-picker-help = Izaberite taster u padajućem meniju, pa pritisnite Dodaj taster.
macro-steps.key = Taster: { $key }
macro-steps.text = Tekst: { $text }
macro-steps.paste = Nalepljeni tekst: { $text }
macro-steps.wait = Sačekaj { $ms } ms
macro-steps.recording-key-help = Pritisnite kombinaciju tastera. Escape otkazuje snimanje.
macro-steps.escaped-help = Koristite \n ili \t za prelome redova i tabulatore, kao i zapise bajtova poput \x1b.
macro-steps.value-wait-for = Tekst koji se čeka
macro-steps.value-call = Makro koji se poziva
macro-steps.value-folder = Naziv fascikle
macro-steps.help-wait-for = Tekst na koji se čeka, i koliko dugo se čeka.
macro-steps.help-call = Naziv makra koji se izvršava.
macro-steps.help-folder = Naziv grupe koraka.
macro-steps.help-mouse = Pokret mišem se čuva kakav je snimljen.
macro-steps.empty = Ovaj makro nema korake.
macro-steps.wait-for = Čekaj na "{ $text }" ({ $timeout })
macro-steps.wait-default = podrazumevano ograničenje
macro-steps.wait-ms = { $ms } ms
macro-steps.mouse = Miš { $kind } na redu { $row }, koloni { $col }
macro-steps.call = Pozovi makro { $name }
macro-steps.folder-one = Fascikla { $name } ({ $count } korak)
macro-steps.folder-few = Fascikla { $name } ({ $count } koraka)
macro-steps.folder-many = Fascikla { $name } ({ $count } koraka)
macro-steps.paused = Pauzirano: { $why }
macro-export.title = Izvoz makra
macro-export.path = Fajl
macro-export.export = Izvezi

# The macro playback's own sentences: the macro that is not there, the
# circle the calls go round and the text that did not appear.
macro-playback.no-macro-named = Nema makra po imenu { $name }, a { $called_from } ga zove.
macro-playback.macros-call-each-other = Makroi se zovu u krug: { $chain }.
macro-playback.calls-too-deep = Pozivi su dublji od granice od { $limit }: { $chain }.
macro-playback.expansion-too-large = Pozivi se šire na više od { $limit } radnji: { $chain }.
macro-playback.text-did-not-appear = Tekst { $text } se nije pojavio za { $ms } ms.

# The broadcast's synchronised scrolling.
broadcast.scroll-detached = { $pane } je skrolovan ručno i više ne prati broadcast

# The file-operation panels: rename, new folder, delete, properties and the
# permission editor.
file-ops.rename.title = Preimenovanje „{ $name }“
file-ops.rename.text = Stavka se preimenuje u folderu u kojem je.
file-ops.rename.label = Novo ime
file-ops.rename.button = Preimenuj
file-ops.rename.empty = Novo ime ne može biti prazno.
file-ops.rename.path = Ime ne može sadržati putanju — to je premeštanje, ne preimenovanje.
file-ops.rename.same = To je ime koje već ima.
file-ops.rename.exists = "{ $name }" već postoji.
file-ops.duplicate.title-for = Dupliranje „{ $name }“
file-ops.duplicate.text = Fajl se kopira na serveru, u folderu u kojem je.
file-ops.duplicate.label = Ime kopije
file-ops.duplicate.button = Dupliraj
file-ops.duplicate.suffix = kopija
file-ops.duplicate.not-a-file = Može se duplirati samo jedan fajl.
file-ops.duplicate.on-server = Kopirano na serveru: "{ $path }".
file-ops.duplicate.through-client = Kopirano preko ovog računara (server nema copy-data): "{ $path }".
# The goal **and** the subject: the panel creates a folder, and the *Create*
# button names the same act. The folder has no name yet — the field is where it
# gets one — so the subject is *a new folder*.
file-ops.new-folder.title = Nova fascikla
file-ops.new-folder.text = Folder se pravi u folderu u kojem je pane.
file-ops.new-folder.label = Ime foldera
file-ops.new-folder.button = Napravi
# Filter panel: cilj i predmet, rečenica koja kaže šta filter
# radi, oznaka polja i dugme koje ga primenjuje. Filter sužava listu pane-a u
# kojem je tastatura.
file-ops.filter.title = Filtriranje liste
file-ops.filter.text = Prikazuju se samo unosi čije ime sadrži tekst. Prazan tekst prikazuje sve unose.
file-ops.filter.label = Tekst
file-ops.filter.button = Filtriraj
file-ops.delete.title-one = Obrisati { $count } fajl?
file-ops.delete.title-few = Obrisati { $count } fajla?
file-ops.delete.title-many = Obrisati { $count } fajlova?
file-ops.delete.body = Biće obrisano: { $names }.
file-ops.delete.and-more = { $names } i još { $count }
file-ops.delete.button = Obriši
file-ops.properties.title = Svojstva
# The panel's title names the file; the heading inside keeps the bare word
# above, because it names the group of rows under it.
file-ops.properties.title-for = Svojstva fajla „{ $name }“
file-ops.properties.name = Ime
file-ops.properties.kind = Vrsta
file-ops.properties.owner = Vlasnik
file-ops.properties.size = Veličina
file-ops.properties.modified = Izmenjeno
file-ops.properties.mode = Režim
file-ops.kind.file = fajl
file-ops.kind.directory = folder
file-ops.kind.symlink = simbolička veza
file-ops.kind.other = ostalo
# The goal **and** the entry — the properties panel's `title-for` route above,
# for the same reason: the title names the entry, the name and not the path.
# The old bare word was also the builder's row-0 `Heading` under this same
# key, which `Modal::new` dropped before it was ever drawn; under a sentence
# title the bare word would only repeat the title bar, so the heading is gone
# with it.
file-ops.chmod.title-for = Promena dozvola za „{ $name }“
file-ops.chmod.mode = Režim (osetka)
file-ops.chmod.user = Korisnik
file-ops.chmod.group = Grupa
file-ops.chmod.other = Ostali
file-ops.chmod.read = Čitanje
file-ops.chmod.write = Pisanje
file-ops.chmod.execute = Izvršavanje
file-ops.chmod.button = Primeni
file-ops.chmod.bad-octal = To nije režim — tri cifre, svaka najviše 7.
transfer-queue.properties = Svojstva…
transfer-queue.permissions = Dozvole…
file-ops.no-entry = Ispod kursora nema stavke.
file-ops.no-remote = Nema udaljene strane — sesija je lokalna.
file-ops.local-delete-failed = Stavka nije obrisana: { $why }
file-ops.local-mkdir-failed = Folder nije mogao da se napravi: { $why }
file-ops.done = { $operation } stavke "{ $path }" je završen.
file-ops.refused = { $operation } stavke "{ $path }" nije uspeo: { $reason }
file-ops.refused-by-server = Server je odbio zahtev: { $detail }.
file-ops.remove-incomplete = Brisanje „{ $path }“ nije završeno: uklonjeno { $removed }, nije moglo da se ukloni { $failed }. Detalji navode svaku stavku.
file-ops.remove-failed-remove = Nije moguće ukloniti „{ $path }“: { $reason }
file-ops.remove-failed-list = Nije moguće pročitati „{ $path }“ da bi se uklonio njegov sadržaj: { $reason }
file-ops.remove-more = … i još { $count } nije moglo da se ukloni.
file-ops.operation.mkdir = novi folder
file-ops.operation.rename = preimenovanje
file-ops.operation.copy = kopiranje
file-ops.operation.remove = brisanje
file-ops.operation.properties = svojstva
file-ops.operation.permissions = Dozvole
file-ops.operation.move = premeštanje
file-ops.operation.filter = filtriranje
file-ops.move.title-for = Premeštanje „{ $name }“
file-ops.move.text = Izmenite putanju da kažete kuda stavka ide: u drugu fasciklu, pod drugim imenom, ili oboje. Putanja koja se završava sa / je fascikla u kojoj stavka zadržava ime.
file-ops.move.label = Novo mesto
file-ops.move.button = Premesti
file-ops.move.empty = Novo mesto ne sme biti prazno.
status.moved = premešteno u { $to }
status.local-files-gone = Ništa nije uklonjeno: obrada lokalnih datoteka je prekinuta.
status.move-failed = premeštanje nije uspelo: { $why }
status.renamed = preimenovano u { $to }
status.rename-failed = preimenovanje nije uspelo: { $why }
file-ops.operation.stat = čitanje atributa

# The SFTP browser's **Download** panel. **Množina** broja je pravilo kataloga
# (`plural.rule`), kao svuda drugde: engleski kaže *download* i *downloads*, srpski
# kaže *preuzimanje*, *preuzimanja* i *preuzimanja*. Svaki red grupe nosi **iste
# zamenjive oznake**.
sftp-download.queued-one = U redu za preuzimanje: { $count } preuzimanje u "{ $folder }".
sftp-download.queued-few = U redu za preuzimanje: { $count } preuzimanja u "{ $folder }".
sftp-download.queued-many = U redu za preuzimanje: { $count } preuzimanja u "{ $folder }".
sftp-picker.asking-save = Preuzimanje pita gde fajl ide.
sftp-picker.asking-open = Slanje pita koje fajlove se šalje.
sftp-picker.cancelled = Ništa nije zakazano — birač fajlova je zatvoren.
# Dijalog je odgovorio, ali je sesija za koju je otvoren međuvremenu zatvorena
# (kritika B2): fajlovi ne idu nigde, i traka kaže zašto.
sftp-picker.session-gone = Sesija za koju su fajlovi traženi je zatvorena — ništa nije zakazano.
sftp-picker.busy = Birač fajlova je već otvoren.
sftp-picker.no-picker = Na ovom računaru nema birača fajlova — otvorena je Files stranica.
sftp-picker.nothing-selected = Ništa nije izabrano — kliknite red
sftp-picker.no-browser = SFTP pretraživač nije otvoren.
sftp-picker.queued-upload-one = U redu za slanje: { $count } otprema.
sftp-picker.queued-upload-few = U redu za slanje: { $count } otpreme.
sftp-picker.queued-upload-many = U redu za slanje: { $count } otprema.
sftp-download.opened = "{ $path }" je preuzet i otvoren.
sftp-download.open-failed = "{ $path }" je preuzet, ali nije mogao biti otvoren: { $reason }

# The edit of a remote file: the *Edit* row, the double click and the conflict
# that is asked about.
transfer-queue.edit = Izmeni…
transfer-queue.sync = Sinhronizuj… (F9)
# Files stranice: dugme **Preimeni** — reč je panelova (*Preimeni*), a
# taster stranice (`F2`).
transfer-queue.rename-entry = Preimeni… (F2)
edit.session-gone = Sesije iz koje je ovo zatraženo više nema; ništa nije urađeno.
edit.downloaded = Preuzeto u { $path }.
edit.conflict.file = { $path } na hostu { $host }
edit.no-cache = Ovaj prozor nema fasciklu za kopije za izmenu
edit.no-remote = Nema udaljene strane — sesija je lokalna.
edit.no-local = Nema lokalnog panea u koji bi se preuzelo.
edit.started = Fajl se menja — privremena kopija je u cache folderu.
edit.downloading = Fajl se preuzima.
edit.ask.title = Otvaranje datoteke
edit.ask.text = Šta treba da se uradi sa ovom datotekom?
edit.ask.open = Otvori u editoru
edit.ask.download = Preuzmi
edit.conflict.title = Fajl je promenjen na serveru
edit.conflict.text = Fajl na serveru je promenjen od preuzimanja. Šta treba da se uradi sa vašom kopijom?
edit.conflict.label = Novo ime
edit.conflict.overwrite = Prepiši
edit.conflict.save-as = Sačuvaj kao…
edit.conflict.discard = Odbaci
edit.uploaded = Snimanje fajla "{ $path }" je na serveru.
edit.discarded = Snimanje fajla "{ $path }" je odbačeno.
edit.saved-as = Snimanje je upisano u "{ $path }".
edit.finished = Izmena fajla "{ $path }" je završena — privremena kopija je obrisana.
edit.failed = Izmena nije uspela: { $reason }
edit.save-failed = Izmena nije stigla na server: { $reason } Vaša kopija je sačuvana: { $path }
edit.copy-kept = Izmena nije na serveru. Vaša kopija je sačuvana: { $path }
edit.kept = Poslednja izmena datoteke { $remote } nije na serveru. Vaša kopija je sačuvana: { $path }
edit.cache-directory-failed = Folder keša { $path } nije mogao da se napravi: { $error }.
edit.launcher-refused = { $name } je tip koji bi sistem pokrenuo, a ne otvorio; podesite editor u Podešavanjima (sftp.editor) da biste ga izmenili
edit.editor-could-not-start = Editor { $program } nije mogao da se pokrene: { $error }.
edit.private-dir-parent-failed = Roditelj privremenog foldera { $path } nije mogao da se napravi: { $error }.
edit.private-dir-failed = Privremeni folder { $path } nije mogao da se napravi: { $error }.
edit.private-dir-owner-only-failed = Privremeni folder { $path } nije mogao da se postavi samo za vlasnika: { $error }.
edit.read-metadata-failed = { $path } nije mogao da se pročita: { $error }
edit.remove-dir-failed = Privremeni folder { $path } nije mogao da se obriše: { $error }.
edit.copy-unreadable-failed = Kopija { $path } nije mogla da se pročita: { $error }.
edit.not-fetched = Fajl nije preuzet: { $failures }.
edit.not-uploaded = Fajl nije otpremljen: { $failures }.
edit.remote-failed = Server nije uspeo: { $detail }.

# Rečenice **samog komandnog reda**.
#
# Jedan ključ za jednu rečenicu: `cli.<komanda>.about` je rečenica koja kaže
# šta komanda radi, a `cli.<komanda>.<opcija>.help` je rečenica te opcije.
# Engleski red je rečenica koju komanda danas ima (doc komentar koji clap
# čita), a srpski red kaže to isto na srpskom.
command.about = emuterra: SSH terminal za više platformi.
command.long-about =
    emuterra: SSH terminal za više platformi.

    Svaka funkcija radi i iz komandne linije.

command.json.help = Izlaz kao JSON (stabilan ugovor za skripte)
command.window.help = Pitaj aktivni prozor (`transfer ls|pause|resume|cancel`, `put`, `get`, `tunnel ls|start|stop`)
command.config.help = Putanja do `settings.toml`
command.ssh_config.help = Putanja do ssh konfiguracije (`~/.ssh/config` podrazumevano)
command.bookmarks.help = Putanja do `bookmarks.toml` (`~/.config/emuterra/bookmarks.toml` podrazumevano)
command.vault.help = Putanja do fajla trezora (`~/.config/emuterra/vault.dat` podrazumevano)
command.profile.help = Profil podešavanja koji se koristi — tabela `[profiles.<name>]`
command.quiet.help = Bez napomena na stderr — podaci na stdout su nepromenjeni
command.verbose.help = reci koji fajl podešavanja i koji profil se koriste
command.yes.help = Ne traži potvrdu
command.timeout.help = Vreme čekanja za IPC poziv prozoru (i za jedan `run` host), u milisekundama
command.color.help = Kada se izlaz boji: `auto`, `always` ili `never`
command.hosts.about = Prikaži hostove iz ssh konfiguracije
command.hosts.query.help = Filtriraj listu upitom
command.hosts.filter.help = Isti filter, pod imenom
command.hosts.all.help = Prikaži i oznake, sa svakim redom koji kaže iz kog fajla je
command.import.about = Uvezi hostove u spremište oznaka
command.import.aliases.help = Aliasi koje se uvoze — ili, sa `--from`, putanja fajla koji se čita pa aliasi koje se uvoze
command.import.group.help = Grupa u koju se stavljaju (podrazumevano grupa izvora)
command.import.from.help = Program iz kojeg se uvozi: `putty`, `rdm`, `securecrt`, `csv` ili `emuterra` (njen šifrovan izvoz)
command.import.map.help = Preslikavanje kolona za CSV: `host=2,port=3,user=4`
command.import.all.help = Uvezi svaki nađeni host
command.import.dry_run.help = Prikaži nađene hostove i ne upisuj ništa
command.import.passphrase_stdin.help = Pročitaj lozinku izvoza sa standardnog ulaza
command.export.about = Izvezi sesije — stablo foldera i, samo kada se traži, lozinke
command.export.format.help = Format: `emuterra`, `json`, `csv`, `xlsx`, `mxtsessions`, `mremoteng` ili `putty`
command.export.path.help = Fajl u koji se piše
command.export.folder.help = Samo ovaj folder — i sve ispod njega
command.export.host.help = Samo ovi hostovi (ponovi zastavicu)
command.export.with_passwords.help = Uključi lozinke (podrazumevano isključeno)
command.export.plaintext.help = Potvrdi da format u običnom tekstu može da drži lozinke
command.export.passphrase_stdin.help = Pročitaj lozinku izvoza sa standardnog ulaza
command.export.mremoteng_password_stdin.help = Pročitaj master lozinku mRemoteNG-a sa standardnog ulaza
command.export.force.help = Prepiši datoteku koja već postoji
command.show.about = Prikaži razrešeni profil jednog hosta — sa poreklom svake vrednosti
command.connect.about = Proveri `ProxyJump` lanac jednog hosta — bez povezivanja
command.connect.alias.help = Host — alias iz ssh konfiguracije
command.connect.dry_run.help = Proveri lanac i ne povezuj se ni sa čim
command.validate.about = Proveri ssh konfiguraciju i prikaži dijagnostiku
command.validate.file.help = Fajl koji se proverava (`~/.ssh/config` podrazumevano)
command.config.about = Podešavanja: čitaj, postavi, ispiši, generiši šemu
command.config.get.about = Vrednost jednog ključa
command.config.set.about = Postavi vrednost i sačuvaj
command.config.list.about = Svi ključevi sa sadašnjim vrednostima
command.config.list.section.help = Odeljak za prikaz: General, Appearance, Terminal, Mouse, Keyboard, Shell, SSH, Transfer, Tunnels, AI, Search ili Advanced
command.config.dump-schema.about = Cela šema sa tipom, podrazumevanom vrednošću i opsegom
command.bookmark.about = Obeleživači: add, edit, ls, mv, rm i drugo
command.bookmark.add.about = Dodaj oznaku
command.bookmark.add.name.help = Ime oznake (ovo je `name` u `bookmarks.toml`, a ne ssh alias)
command.bookmark.add.hostname.help = Adresa hosta — obavezna, oznaka bez hosta nema šta da otvori
command.bookmark.add.user.help = Korisnik sa kojim se prijavljuje
command.bookmark.add.port.help = SSH port (podrazumevano 22)
command.bookmark.add.group.help = Grupa u stablu pregledača
command.bookmark.add.alias.help = Alias iz `~/.ssh/config` koji ova oznaka prekriva
command.bookmark.add.note.help = Slobodan tekst
command.bookmark.add.tags.help = Oznaka; ponovi za više (`--tag a --tag b`)
command.bookmark.add.password_save.help = Pravilo čuvanja lozinke: podrazumevano dolazi iz `ssh.password_policy` i `ssh.save_passwords`; ovo je prekidač, a ne unos lozinke
command.bookmark.add.no_password_save.help = Nemoj da čuvaš lozinku za ovu oznaku (prekriva `--password-save`)
command.bookmark.add.preset.help = Preset čija podešavanja nova oznaka počinje
command.bookmark.add.legacy_algorithms.help = Ponudi stare (slabe) algoritme za ovaj host: SHA-1, `3des-cbc` i `ssh-rsa` ključ hosta
command.bookmark.add.startup_macro.help = Makro koji ovaj host pokreće pri povezivanju
command.bookmark.add.no_startup_macro.help = Nemoj da pokrećeš makro pri povezivanju ovog hosta — briše zapečćeni makro koji oznaka nosi
command.bookmark.rm.about = Ukloni oznaku po imenu (izlaz 5 ako ne postoji)
command.bookmark.rm.name.help = Ime oznake
command.bookmark.tag.about = Upravljaj oznakama jednog hosta
command.bookmark.tag.add.about = Dodaj jednu normalizovanu oznaku na oznaku (bookmark)
command.bookmark.tag.rm.about = Ukloni jednu oznaku, ili sve kada TAG nije naveden
command.bookmark.tag.ls.about = Prikaži oznake jedne oznake (bookmarka)
command.bookmark.mv.about = Premesti oznaku u folder — ili izvan svakog foldera
command.bookmark.mv.name.help = Ime oznake
command.bookmark.mv.to.help = Folder u koji se premešta (prazno = bez foldera)
command.bookmark.mv.before.help = Stavi ga odmah ispred ove oznake, u njenom folderu
command.bookmark.mv.after.help = Stavi ga odmah iza ove oznake, u njenom folderu
command.bookmark.rename.about = Preimenuj oznaku
command.bookmark.rename.from.help = Sadašnje ime oznake
command.bookmark.rename.to.help = Novo ime oznake
command.bookmark.cp.about = Kopiraj oznaku pod drugim imenom
command.bookmark.cp.name.help = Oznaka koja se kopira
command.bookmark.cp.to.help = Ime kopije
command.bookmark.edit.about = Promeni polja oznake — samo imena
command.bookmark.edit.name.help = Ime oznake
command.bookmark.edit.group.help = Folder u kojem je (prazno = bez foldera)
command.bookmark.edit.port.help = SSH port
command.bookmark.edit.user.help = Korisnik sa kojim se prijavljuje
command.bookmark.edit.note.help = Slobodan tekst
command.bookmark.edit.hostname.help = Adresa hosta
command.bookmark.edit.startup_macro.help = Makro koji ovaj host pokreće pri povezivanju
command.bookmark.edit.no_startup_macro.help = Nemoj da pokrećeš makro pri povezivanju ovog hosta — briše zapečćeni makro koji oznaka nosi
command.bookmark.restore.about = Vrati `bookmarks.toml` iz najnovije rezervne kopije koja se još čita
command.bookmark.restore.from.help = Rezervna kopija koja se vraća (`bookmarks.toml.N`); podrazumevano najnovija koja se čita
command.bookmark.ls.about = Prikaži oznake (opciono po grupi)
command.bookmark.ls.group.help = Samo oznake iz ove grupe
command.bookmark.preset.about = Preseti sesija — sačuvaj, primeni, ispiši, obriši
command.bookmark.preset.save.about = Sačuvaj podešavanja sesije kao preset
command.bookmark.preset.save.name.help = Ime prezeta
command.bookmark.preset.save.from.help = Host čija se podešavanja sesije hvataju
command.bookmark.preset.apply.about = Koristi preset za nove sesije
command.bookmark.preset.apply.name.help = Ime prezeta
command.bookmark.preset.ls.about = Prikaži presete i koji dobijaju nove sesije
command.bookmark.preset.rm.about = Ukloni preset (izlaz 5 ako takvog prezeta nema)
command.bookmark.preset.rm.name.help = Ime prezeta
command.folder.about = Folderi stabla oznaka — dodaj, obriši, preimenuj, ispiši
command.folder.add.about = Napravi folder — i onaj koji još nema nijedan host
command.folder.add.path.help = Puna putanja foldera (`PROD/db`)
command.folder.rm.about = Ukloni folder — i samo prazan
command.folder.rm.path.help = Puna putanja foldera
command.folder.rename.about = Preimenuj folder — i hostove u njemu
command.folder.rename.from.help = Sadašnja putanja foldera
command.folder.rename.to.help = Nova putanja foldera
command.folder.mv.about = Premesti folder u drugi folder — sa hostovima i podfolderima
command.folder.mv.path.help = Puna putanja foldera
command.folder.mv.to.help = Folder u koji se premešta (prazno = vrh stabla)
command.folder.ls.about = Prikaži foldere
command.known-hosts.about = Ključevi hostova koje ova mašina zna — ispiši, obriši, dodaj
command.known-hosts.ls.about = Prikaži zabeležene ključeve hostova
command.known-hosts.ls.alias.help = Host (alias iz ssh konfiguracije, ili ime hosta)
command.known-hosts.ls.file.help = Fajl koji se čita (`known_hosts` korisnika podrazumevano)
command.known-hosts.rm.about = Ukloni unose jednog hosta
command.known-hosts.rm.host.help = Host (alias iz ssh konfiguracije, ili ime hosta)
command.known-hosts.rm.port.help = Port (22 podrazumevano)
command.known-hosts.rm.file.help = Fajl iz kojeg se uklanja (`known_hosts` korisnika podrazumevano)
command.known-hosts.add.about = Dodaj ključ hosta, posle poređenja otiska
command.known-hosts.add.alias.help = Host (alias iz ssh konfiguracije, ili ime hosta)
command.known-hosts.add.accept_fingerprint.help = Otisak koji se prihvata, u obliku koji štampa `ssh-keygen -l`: `SHA256:…`
command.known-hosts.add.file.help = Fajl u koji se piše (`known_hosts` korisnika podrazumevano)
command.known-hosts.add.replace.help = Zameni unos koji host već ima ključem iste vrste
command.secret.about = Sačuvani tajni podaci — ispiši, obriši, postavi, otključaj, preuzmi
command.secret.ls.about = Prikaži sačuvane tajne podatke — samo ključeve, nikada vrednosti
command.secret.ls.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.secret.rm.about = Ukloni jedan sačuvani tajni podatak
command.secret.rm.target.help = Alias iz ssh konfiguracije, ili sam ključ (`v1/user@host:port`)
command.secret.rm.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.secret.set.about = Sačuvaj lozinku jednog hosta
command.secret.set.target.help = Alias iz ssh konfiguracije, ili sam ključ (`v1/user@host:port`)
command.secret.set.stdin.help = Pročitaj lozinku sa standardnog ulaza umesto sa terminala
command.secret.unlock.about = Otvori spremište i reci koji je njegov backend
command.secret.unlock.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.secret.get.about = Prikaži vrednost sačuvanog tajnog podatka — samo sa `--reveal`
command.secret.get.target.help = Alias iz ssh konfiguracije, ili sam ključ (`v1/user@host:port`)
command.secret.get.reveal.help = Prikaži vrednost
command.secret.get.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.ai.about = AI pomoćnik: ključ, podešavanje, radnje, revizioni dnevnik i fajl profila
command.ai.key.about = AI-jev ključ u spremištu poverilnica — postavi, ispiši, obriši
command.ai.key.set.about = Sačuvaj ključ jednog polja jednog profila
command.ai.key.set.profile_name.help = Profil kojem ključ pripada — `default`
command.ai.key.set.field.help = Polje kojem ključ pripada — `anthropic`
command.ai.key.set.stdin.help = Pročitaj ključ sa standardnog ulaza umesto sa terminala
command.ai.key.ls.about = Prikaži AI-jeve ključeve — samo reference, nikada vrednosti
command.ai.key.ls.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.ai.key.rm.about = Ukloni jedan AI-jev ključ
command.ai.key.rm.profile_name.help = Profil kojem ključ pripada — `default`
command.ai.key.rm.field.help = Polje kojem ključ pripada — `anthropic`
command.ai.key.rm.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.ai.test.about = Proveri AI-jevo podešavanje — profil, model, ključ i adresu
command.ai.test.ai_profile.help = Profil `ai.toml` koji se proverava — `default`
command.ai.models.about = Prikaži modele koje adresa nudi
command.ai.models.ai_profile.help = Profil `ai.toml` čiji se modeli ispisuju — `default`
command.ai.explain.about = Objasni tekst fajla ili standardnog ulaza
command.ai.fix.about = Predloži popravku greške u fajlu ili na standardnom ulazu
command.ai.command.about = Pretvori zahtev običnim jezikom u komandu i ispiši je
command.ai.command.request.help = Zahtev, običnim jezikom — `-` ga čita sa standardnog ulaza
command.ai.command.file.help = Pročitaj zahtev iz ovog fajla umesto iz argumenta
command.ai.command.ai_profile.help = Profil `ai.toml` koji se koristi — podrazumevano `ai.profile` iz podešavanja
command.ai.translate.about = Prevedi tekst fajla ili standardnog ulaza
command.ai.summarise.about = Sažmi tekst fajla ili standardnog ulaza
command.ai.vision.about = Pitaj model o fajlu slike
command.ai.vision.image.help = Fajl slike koji se šalje
command.ai.vision.prompt.help = Pitanje o slici (podrazumevano opis)
command.ai.vision.ai_profile.help = Profil `ai.toml` koji se koristi — podrazumevano `ai.profile` iz podešavanja
command.ai.audit.about = Odluke u zapisu revizije — i nikada sadržaj
command.ai.check-command.about = Reci šta MCP pravila za komande misle o komandi, SQL tekstu ili skripti
command.ai.check-command.sql.help = Čitaj tekst kao SQL
command.ai.check-command.script.help = Čitaj tekst kao sadržaj skripte sa ovom ekstenzijom
command.ai.check-command.text.help = Tekst, ili `@FILE` da se pročita iz fajla
command.ai.init.about = Napiši podrazumevani `ai.toml` — i nikada preko fajla koji postoji
command.ai.init.file.help = Napiši fajl profila ovde umesto u `<config>/ai.toml`
command.mcp.about = MCP server i klijent preko standardnog ulaza i izlaza ili mreže
command.mcp.stdio.help = Govori preko standardnog ulaza i standardnog izlaza — prenos servera
command.mcp.url.help = Razgovaraj sa MCP serverom preko mreže — URL slušaloca
command.mcp.method.help = JSON-RPC metod koji klijent šalje — `initialize` je podrazumevano
command.mcp.params.help = Parametri poziva klijenta, kao JSON
command.vault.about = Fajl trezora — init, status, passwd, remember, forget
command.vault.init.about = Napravi trezor
command.vault.init.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.vault.status.about = Prikaži trezor: gde je, da li postoji i koliko unosa drži
command.vault.status.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.vault.passwd.about = Promeni master lozinku
command.vault.passwd.stdin.help = Pročitaj master lozinke sa standardnog ulaza umesto sa terminala
command.vault.remember.about = Zapamti master lozinku na ovom računaru
command.vault.remember.stdin.help = Pročitaj master lozinku sa standardnog ulaza umesto sa terminala
command.vault.forget.about = Zaboravi zapamćenu master lozinku
command.crash.about = Fajlovi pada — ispiši, prikaži i nacrt koji ih šalje
command.crash.ls.about = Prikaži fajlove pada, najstarije prve
command.crash.ls.dir.help = Folder koji se ispisuje — podrazumevano sopstveni programski
command.crash.show.about = Prikaži jedan izveštaj
command.crash.show.file.help = Izveštaj koji se prikazuje — putanja, ili ime sa spiska `crash ls`
command.crash.draft.about = Prikaži nacrt koji ga šalje
command.crash.draft.file.help = Izveštaj koji se pravi nacrt — putanja, ili ime sa spiska `crash ls`
command.update.about = Ažuriranje — proveri, instaliraj, vrati nazad
command.update.check.about = Proveri da li je ponuđena novija verzija
command.update.install.about = Preuzmi noviju verziju i pripremi je za sledeći start
command.update.rollback.about = Vrati prethodnu verziju
command.launch.about = Pokreni prozor, primeni pripremljeno ažuriranje ili vrati verziju koja ne uspe da se pokrene
command.launch.args.help = Argumenti za prozor
command.licenses.about = Obaveštenja trećih strana — gde su i šta ima u sebi
command.licenses.notices.help = Fajl obaveštenja koji se čita — podrazumevano onaj pored programa
command.key.about = Privatni ključ jednog hosta — zameni, instaliraj, ključ foldera i status
command.key.rotate.about = Zameni privatni ključ jednog hosta
command.key.rotate.alias.help = Host — alias iz ssh konfiguracije
command.key.rotate.keep_old.help = Zadrži stari ključ na serveru
command.key.rotate.key_type.help = Vrsta ključa koji se generiše (`ssh.keygen_type` podrazumevano)
command.key.rotate.key.help = Na koji ključ host prelazi: `group`, `host` ili fajl ključa
command.key.rotate.remember.help = Zapamti lozinku koju host traži
command.key.rotate.stdin.help = Pročitaj tajne podatke sa standardnog ulaza umesto sa terminala
command.key.install.about = Instaliraj ključ na host koji koristi lozinku
command.key.install.alias.help = Host — alias iz ssh konfiguracije
command.key.install.key_type.help = Vrsta ključa koji se generiše (`ssh.keygen_type` podrazumevano)
command.key.install.key.help = Koji ključ: `group`, `host` ili fajl ključa — kao za `rotate`
command.key.install.remember.help = Zapamti lozinku koju host traži
command.key.install.stdin.help = Pročitaj tajne podatke sa standardnog ulaza umesto sa terminala
command.key.status.about = Prikaži da li svaki host u folderu bočne trake koristi ključ foldera
command.key.status.group.help = Puna putanja foldera — `B/C` za podfolder `C` foldera `B`
command.key.status.stdin.help = Pročitaj master lozinku trezora sa standardnog ulaza
command.key.folder.about = Prikaži ili postavi ključ foldera u bočnoj traci
command.key.folder.path.help = Puna putanja foldera — `B/C` za podfolder `C` foldera `B`
command.key.folder.set.help = Koristi ovaj postojeći fajl privatnog ključa za hostove foldera
command.key.folder.generate.help = Generiši jedan ključ za ovaj folder
command.key.folder.clear.help = Zaboravi izbor foldera
command.key.folder.stdin.help = Pročitaj master lozinku trezora sa standardnog ulaza
command.key.generate.about = Generiši par ključeva
command.key.generate.path.help = Gde se piše privatni ključ
command.key.generate.key_type.help = Vrsta ključa (`ssh.keygen_type` podrazumevano)
command.key.generate.comment.help = Komentar koji se upisuje u javni ključ
command.key.generate.no_passphrase.help = Napiši ključ bez lozinke
command.key.generate.stdin.help = Pročitaj lozinku ključa sa standardnog ulaza umesto sa terminala
command.version.about = Verzija i podaci o build-u
command.syntax.about = Sintaksa korisnika — ispiši, uvezi, izvezi
command.syntax.ls.about = Prikaži definicije — ugrađene i osam korisničkih mesta
command.syntax.import.about = Uvezi `.msyn` fajl u korisničko mesto
command.syntax.import.file.help = `.msyn` fajl koji se uvozi
command.syntax.import.slot.help = Mesto u koje se uvozi (podrazumevano prvo prazno)
command.syntax.export.about = Izvezi definiciju u `.msyn` fajl
command.syntax.export.name.help = Definicija koja se izvozi — ugrađeni preset ili `custom-1`…`custom-8`
command.syntax.export.file.help = Fajl u koji se piše
command.macro.about = Makroi — ispiši, prikaži, obriši, uvezi, izvezi, proveri, pokreni
command.tunnel.about = Tuneli — ispiši, dodaj, obriši, pokreni, status
command.put.about = Pošalji fajlove na host — `emt put LOCAL... HOST:REMOTE`
command.put.paths.help = Lokalni fajlovi ili folderi — i poslednji je `HOST:REMOTE`
command.put.verify.help = Do koje mere se fajl proverava
command.put.parallel.help = Koliko fajlova istovremeno ide
command.put.stdin.help = Pročitaj lozinku hosta sa standardnog ulaza
command.get.about = Preuzmi fajlove sa hosta — `emt get HOST:REMOTE... LOCAL`
command.get.paths.help = Udaljeni fajlovi — i poslednji je lokalni folder
command.get.verify.help = Do koje mere se fajl proverava
command.get.parallel.help = Koliko fajlova istovremeno ide
command.get.stdin.help = Pročitaj lozinku hosta sa standardnog ulaza
command.transfer.about = Red — ispiši, pauziraj, nastavi, otkaži
command.transfer.ls.about = Prikaži prenose koje red zna
command.transfer.pause.about = Pauziraj prenos
command.transfer.pause.id.help = Zadatak — putanja fajla
command.transfer.pause.all.help = Svaki zadatak u redu
command.transfer.resume.about = Nastavi pauzirane prenose ovde
command.transfer.resume.id.help = Zadatak — putanja fajla
command.transfer.resume.all.help = Svaki zadatak koji se može nastaviti
command.transfer.cancel.about = Otkaži prenos
command.transfer.cancel.id.help = Zadatak — putanja fajla
command.transfer.cancel.all.help = Svaki zadatak u redu
command.transfer.sweep.about = Ukloni delimične fajlove koje su prenosi ostavili
command.transfer.rm.about = Ukloni završen prenos iz dnevnika
command.transfer.clear.about = Ukloni sve završene i otkazane prenose iz dnevnika
command.sftp.about = Pregledaj host preko SFTP-a — REPL ili jedna komanda
command.sftp.host.help = Host — alias iz ssh konfiguracije
command.sftp.command.help = Komanda koja se izvršava i njene argumente
command.sftp.batch.help = Izvrši komande iz fajla, po jednu u redu
command.sftp.stdin.help = Pročitaj lozinku hosta sa standardnog ulaza
command.sftp.scp.help = Koristi SCP umesto SFTP-a u ovoj sesiji
command.diff.about = Uporedi dva foldera — a sa `--text`, dva fajla
command.diff.left.help = Leva strana — folder ili `HOST:PATH`
command.diff.right.help = Desna strana — folder ili `HOST:PATH`
command.diff.checksum.help = Uporedi sadržaj, a ne samo veličinu i vreme
command.diff.text.help = Uporedi dva fajla kao tekst, u objedinjenom obliku koji štampa `diff -u`
command.diff.stdin.help = Pročitaj lozinku hosta sa standardnog ulaza
command.sync.about = Kopiraj folder — jednosmerno, sa izvora na odredište
command.sync.source.help = Izvorni folder — istina
command.sync.destination.help = Odredišni folder — ono što se pravi da mu odgovara
command.sync.delete.help = Ukloni ono što je samo na odredištu
command.sync.dry_run.help = Prikaži plan i ne upisuj ništa
command.sync.checksum.help = Uporedi sadržaj, a ne samo veličinu i vreme
command.sync.stdin.help = Pročitaj lozinku hosta sa standardnog ulaza
command.edit.about = Izmeni fajl na hostu — `emt edit HOST:PATH [--editor PROG]`
command.edit.target.help = Fajl — `HOST:PATH`
command.edit.editor.help = Program editora — samo za ovaj put
command.edit.stdin.help = Pročitaj lozinku hosta sa standardnog ulaza
command.keybinds.about = Tabela radnji koje se mogu vezati — ispiši
command.keybinds.list.about = Prikaži svaku radnju koja se može vezati, sa nizom koji važi
command.keybinds.export.about = Napiši tipke vezivanja u fajl, u obliku `settings.toml`
command.keybinds.export.out.help = Fajl u koji se piše; stdout kada nije naveden
command.keybinds.import.about = Pročitaj tipke vezivanja iz fajla u podešavanja
command.keybinds.import.file.help = Fajl koji se čita
command.exec.about = Pokreni komandu na hostu — `emt exec HOST [-- CMD…]`
command.exec.args.help = Zastavice, host i komanda
command.ssh.about = Otvori sesiju na hostu — `emt ssh HOST [CMD…]`
command.ssh.args.help = Zastavice, host i komanda
command.run.about = Pokreni jednu komandu na mnogo hostova — grupa, upit ili spisak
command.run.aliases.help = Hostovi, po aliasu
command.run.group.help = Folder iz bočne trake ili grupa iz ssh konfiguracije, sa podfolderima
command.run.filter.help = Upit trake — `user:`, `group:`, `port:`, `host:` ili reč
command.run.targets.help = Fajl aliasa, po jedan u redu (`#` započinje komentar)
command.run.jump_host.help = Skok-host (`-J`)
command.run.parallel.help = Koliko hostova radi istovremeno
command.run.timeout.help = Koliko sekundi jedan host može trajati
command.run.kill_on_failure.help = Zaustavi hostove u redu i one koji rade pri prvom neuspehu
command.run.dry_run.help = Prikaži svaki host i komandu koju bi pokrenuo — i ne pokreni ništa
command.run.stream.help = Strim: jedan blok po hostu (podrazumevano)
command.run.unified.help = Ojedinjeni zapis: svaki red počinje sa `host: `
command.run.csv.help = CSV zapis, za tabelu
command.run.command.help = Komanda, posle `--`
command.serial.about = Serijska konzola — `ls`, `open`, `send`, `recv`
command.serial.ls.about = Prikaži serijske portove ove mašine
command.serial.open.about = Prikači terminal na port ili na sačuvani serijski profil
command.serial.open.target.help = Putanja porta, ili ime serijskog profila
command.serial.send.about = Piši bajtove fajla u port, kakvi jesu
command.serial.send.port.help = Putanja porta, ili ime sačuvanog profila
command.serial.send.file.help = Fajl čiji se bajtovi pišu
command.serial.recv.about = Čitaj sa porta i piši bajtove na standardni izlaz
command.serial.recv.port.help = Putanja porta, ili ime sačuvanog profila
command.serial.recv.timeout.help = Stani posle ovoliko sekundi, šta god je stiglo
command.serial.recv.until.help = Stani kad ovaj tekst stigne — i ispiši ga sa bajtovima pre njega
command.doctor.about = reci šta je ova instalacija — build, putanje i podešavanja
command.askpass.about = Odgovori na pitanje koje postavlja drugi program — protokol `SSH_ASKPASS`
command.askpass.prompt.help = Pitanje, tačno kako ga je napisao program koji ga je postavio
command.diagnostics.about = Fajlovi koje možeš da priložiš zahtevu za podršku
command.diagnostics.bundle.about = Napiši snop dijagnostike — zip sa izveštajem u njemu
command.diagnostics.bundle.path.help = Fajl u koji se piše
command.shell-integration.about = Integracija sa shellom — status, ispiši, instaliraj, ukloni
command.shell-integration.status.about = Šta je instalirano, po shellu
command.shell-integration.print.about = Isječak za udaljeni host
command.shell-integration.print.shell.help = Shell: `bash`, `zsh` ili `fish`
command.shell-integration.install.about = Instaliraj blok u lokalni rc fajl
command.shell-integration.install.shell.help = Shell: `bash`, `zsh` ili `fish`
command.shell-integration.uninstall.about = Ukloni blok iz lokalnog rc fajla
command.shell-integration.uninstall.shell.help = Shell: `bash`, `zsh` ili `fish`
command.paste-check.about = Analiziraj nalepanje — ista analiza koju prozor radi pre nego što se rizično nalepanje potvrdi
command.paste-check.file.help = Fajl koji se analizira — `-` ili ništa znači standardni ulaz
command.completions.about = Skripta za dopunu u shellu — bash, zsh, fish ili PowerShell
command.completions.shell.help = Shell za koji se piše
command.docs.about = Korisnički vodič, van mreže — `emt docs [TOPIC]`
command.history.about = Komande koje je ovaj program izvršio
command.docs.topic.help = Tema (oznaka stranice, onako kako je spisak pokazuje)
command.shim.about = Omotač za `ssh` — ispiše se, nikada se ne piše na disk
command.shim.shell.help = Shell za koji se piše
command.open.about = Otvori karticu u aktivnom prozoru — `emt open HOST…`
command.open.hosts.help = Hostovi — aliasi iz ssh konfiguracije
command.open.new_window.help = Otvori novi prozor aktivnog programa sa novim lokalnim shellom, umesto kartice
command.open.wait.help = Čekaj dok se kartica ne zatvori
command.open.layout.help = Raspored nove kartice: `v`, `h` ili `quad`
command.open.title.help = Naslov za novu karticu
command.open.focus.help = Daj fokus novoj kartici (podrazumevano)
command.open.no_focus.help = Ostavi tastaturu gde jeste
command.tabs.about = Kartice koje aktivni prozor ima otvorene
command.close.about = Zatvori karticu aktivnog prozora
command.close.id.help = Id kartice — onaj koji štampa `emt tabs`
command.broadcast.about = Piši tekst u panele aktivnog prozora
command.broadcast.all.help = Piši u svaki panel
command.broadcast.tab.help = Piši u panele ove kartice
command.broadcast.text.help = Tekst koji se piše
command.session.about = Pokreni komandu u terminal sesiji aktivnog prozora ili sačekaj njen izlaz
command.session.run.about = Pokreni komandu u vidljivoj sesiji i sačekaj da se završi
command.session.run.session.help = Id sesije — identifikator kartice ili krila
command.session.run.command.help = Komandna linija — navedite je posle `--`
command.session.run.timeout_ms.help = Najduže vreme čekanja, u milisekundama
command.session.screen.about = Prikaži ekran sesije kakav je sada
command.session.screen.session.help = Oznaka sesije — id taba ili okna
command.session.key.about = Pritisni taster u sesiji, na primer `ctrl+c`
command.session.key.session.help = Oznaka sesije — id taba ili okna
command.session.key.key.help = Taster: `enter`, `up`, `f10`, `ctrl+c`
command.session.wait.about = Sačekaj novi izlaz u sesiji
command.session.wait.session.help = Id sesije — identifikator kartice ili krila
command.session.wait.pattern.help = Tekst koji se čeka
command.session.wait.quiet_ms.help = Koliko izlaz mora biti tih, u milisekundama
command.session.wait.timeout_ms.help = Najduže vreme čekanja, u milisekundama
command.daemon.about = Pokreni prozor i odvoji se
command.daemon.background.help = Pokreni prozor u pozadini
# Rečenice **samog komandnog reda** o greškama i napomenama.
command.edit.not-a-host-file = { $path } nije fajl na hostu
command.edit.usage-hint = emt edit HOST:PATH
command.edit.empty-path = putanja je prazna
command.edit.save-uploaded = snimanje je otpremljeno
command.edit.saved-as = snimanje je upisano u { $path }
command.edit.not-changed = fajl nije promenjen
command.edit.uploaded.one = fajl je otpremljen ({ $count } snimanje)
command.edit.uploaded.few = fajl je otpremljen ({ $count } snimanja)
command.edit.uploaded.many = fajl je otpremljen ({ $count } snimanja)
command.edit.save-discarded = snimanje je odbačeno
command.edit.save-not-uploaded = snimanje nije otpremljeno: { $outcome }
command.edit.conflict-question = fajl je na serveru promenjen od preuzimanja
command.edit.conflict-choices = prepiši / sačuvaj kao / odbaci?
command.edit.no-answer = na pitanje nije odgovoreno
command.edit.new-name = novo ime:
command.edit.answer-not-read = odgovor nije mogao da se pročita: { $error }
command.progress.failed = { $name } — nije stigao

# Iste komande kao gore — makroi i tuneli.
command.macro.ls.about = Prikaži makroe koji postoje
command.macro.show.about = Prikaži korake jednog makroa
command.macro.show.name.help = Ime makroa
command.macro.rm.about = Ukloni makro
command.macro.rm.name.help = Ime makroa
command.macro.import.about = Uvezi fajl makroa u spremište
command.macro.import.file.help = Fajl koji se čita
command.macro.import.force.help = Zameni makro istog imena koji već postoji
command.macro.export.about = Izvezi makro u fajl
command.macro.export.name.help = Ime makroa
command.macro.export.file.help = Fajl u koji se piše
command.macro.check.about = Proveri pozive jednog makroa — onaj koji nedostaje, krug, lanac predugačak
command.macro.check.name.help = Ime makroa
command.macro.play.about = Pokreni makro u aktivnom prozoru
command.macro.play.name.help = Ime makroa
command.macro.play.tab.help = Kartica na kojoj se pokreće (podrazumevano: aktivna kartica)
command.tunnel.ls.about = Prikaži sačuvane tunele — iz fajla i iz oznaka
command.tunnel.add.about = Sačuvaj tunel
command.tunnel.add.name.help = Ime tunela
command.tunnel.add.local.help = Lokalno preusmeravanje (`-L`): slušalac ovde, kanal tamo
command.tunnel.add.remote.help = Udaljeno preusmeravanje (`-R`): server sluša, ovaj program prenosi
command.tunnel.add.dynamic.help = SOCKS5 proksi (`-D`): klijent sam bira cilj
command.tunnel.add.spec.help = Specifikacija — `[bind:]port:host:hostport` (`[bind:]port` za `-D`)
command.tunnel.add.host.help = Host kroz koji tunel ide — alias sesije
command.tunnel.add.expose.help = Bind je izvan loopback-a i to se traži
command.tunnel.rm.about = Ukloni sačuvani tunel
command.tunnel.rm.name.help = Ime tunela
command.tunnel.start.about = Pokreni tunel u prvom planu, dok se ne prekine
command.tunnel.start.name.help = Ime tunela
command.tunnel.start.expose.help = Bind je izvan loopback-a i to se traži
command.tunnel.stop.about = Zaustavi tunel aktivnog prozora (samo sa `--window`)
command.tunnel.stop.name.help = Ime ili id tunela
command.tunnel.status.about = Prikaži sačuvani tunel i da li je njegov port sada slobodan
command.tunnel.status.name.help = Ime tunela

# The **long help** of the command line — the paragraphs under the flags and
# the commands' own `--help` prose.
#
# One row per paragraph block: `command.<command path>.<flag>.long-help`
# and `command.<command path>.long-about`. The English row is the text
# clap has today, byte for byte; the Serbian row says it in Serbian. A
# **blank** line between two lines of a row is the paragraph break.

command.window.long-help =
    Pitaj aktivni prozor (`transfer ls|pause|resume|cancel`, `put`, `get`, `tunnel ls|start|stop`)

    Važi za `transfer`, `put`, `get` i `tunnel`: zahtev ide pokrenutom prozoru, njegovom redu prenosa i panelu Tuneli. Ako prozor ne radi, komanda završava kodom 9.

command.profile.long-help =
    Profil podešavanja koji se koristi — tabela `[profiles.<name>]`

    Ključevi iz profila imaju prednost nad `settings.toml`; isto radi `EMUTERRA_PROFILE`, a opcija ima prednost. Nepoznat profil daje kod 8, a `config set` se uz profil odbija (kod 2).

command.quiet.long-help =
    Bez napomena na stderr — podaci na stdout su nepromenjeni

    Greške se i dalje prijavljuju. Promenljiva okruženja: `EMUTERRA_QUIET`.

command.verbose.long-help =
    reci koji fajl podešavanja i koji profil se koriste

    Promenljiva okruženja: `EMUTERRA_VERBOSE`.

command.yes.long-help =
    Ne traži potvrdu

    Promenljiva okruženja: `EMUTERRA_YES`.

command.timeout.long-help =
    Vreme čekanja za IPC poziv prozoru (i za jedan `run` host), u milisekundama

    Promenljiva okruženja: `EMUTERRA_TIMEOUT`. Podrazumevana vrednost za pozive prozoru je `cli.ipc_timeout_ms`; pri otvaranju SSH veze zamenjuje `ssh.connect_timeout_ms`.

command.color.long-help =
    Kada se izlaz boji: `auto`, `always` ili `never`

    Promenljiva okruženja: `EMUTERRA_COLOR`.

command.hosts.query.long-help =
    Filtriraj listu upitom

    Pojam se poklapa sa delom alijasa; uz `ui.sidebar_filter_mode = "fuzzy"` sa slovima po redosledu (`wb1` nalazi `web-1`). `user:`, `group:`, `port:` i `host:` porede razrešene vrednosti.

command.hosts.all.long-help =
    Prikaži i oznake, sa svakim redom koji kaže iz kog fajla je

    Host koji je i u ssh konfiguraciji i među obeleživačima prikazuje se po jednom za svaki izvor.

command.import.long-about =
    Uvezi hostove u spremište oznaka

    `emt import <alias>…` dodaje hostove iz ssh konfiguracije u obeleživače. `--from <program> <putanja> [alias…]` čita `putty`, `rdm`, `securecrt`, `csv` ili `emuterra` (`.emtexport`, traži se lozinka izvoza) i ništa ne upisuje dok ne navedete hostove ili `--all`. Već uvezeni alijasi se preskaču.

command.import.map.long-help =
    Preslikavanje kolona za CSV: `host=2,port=3,user=4`

    Kolona je broj (od 1) ili naziv iz zaglavlja; bez ovoga se preslikavanje pogađa iz zaglavlja.

command.export.long-about =
    Izvezi sesije — stablo foldera i, samo kada se traži, lozinke

    Formati: `emuterra` (`.emtexport`, uvek šifrovan), `json`, `csv`, `xlsx`, `mxtsessions`, `mremoteng` i `putty`. Lozinke se izostavljaju osim uz `--with-passwords`; `json`, `csv` i `xlsx` tada traže i `--plaintext`.

command.export.folder.long-help =
    Samo ovaj folder — i sve ispod njega

    Puna putanja, na primer `PROD/db`.

command.export.plaintext.long-help =
    Potvrdi da format u običnom tekstu može da drži lozinke

    Svako ko otvori `json`, `csv` ili `xlsx` fajl može da pročita lozinke u njemu.

command.export.force.long-help =
    Prepiši datoteku koja već postoji
command.export.mremoteng_password_stdin.long-help =
    Pročitaj master lozinku mRemoteNG-a sa standardnog ulaza

    Bez ovoga fajl koristi podrazumevanu glavnu lozinku programa mRemoteNG, koja ne štiti sadržaj.

command.connect.long-about =
    Proveri `ProxyJump` lanac jednog hosta — bez povezivanja

    Lanac se razrešava, proverava na petlje i dubinu (`ssh.jump_max_depth`) i ispisuje; ništa se ne povezuje. `--dry-run` je obavezan.

command.bookmark.long-about =
    Obeleživači: add, edit, ls, mv, rm i drugo

    Čuvaju se u `bookmarks.toml`; `--json` daje stabilnu šemu.

command.bookmark.add.long-about =
    Dodaj oznaku

    Ime koje već postoji se odbija (kod 8).

command.bookmark.add.preset.long-help =
    Preset čija podešavanja nova oznaka počinje

    Sadrži samo podešavanja sesije, ne host: prijavu, čuvanje lozinke, stare algoritme, fajl ključa i sintaksu. Bez opcije se koristi podrazumevani šablon koji postavlja `bookmark preset apply`.

command.bookmark.add.legacy_algorithms.long-help =
    Ponudi stare (slabe) algoritme za ovaj host: SHA-1, `3des-cbc` i `ssh-rsa` ključ hosta

    Podešavanja `ssh.legacy_algorithms` i `ssh.allow_legacy_algorithms_per_host` i dalje odlučuju da li host sme da ih koristi.

command.bookmark.add.startup_macro.long-help =
    Makro koji ovaj host pokreće pri povezivanju

    Ime mora postojati u `macro.directory`. Obeleživač čuva makro šifrovan, nikad kao čist tekst.

command.bookmark.mv.long-about =
    Premesti oznaku u folder — ili izvan svakog foldera

    Prazan `--to` ga premešta na vrh stabla. `--before` i `--after` ga stavljaju pored drugog obeleživača, u njegov folder.

command.folder.mv.long-about =
    Premesti folder u drugi folder — sa hostovima i podfolderima

    Prazan `--to` ga pravi folderom najvišeg nivoa. Folder ne može u samog sebe ni u svoje podfoldere.

command.bookmark.rename.long-about =
    Preimenuj oznaku

    Zauzeto ime se odbija.

command.bookmark.cp.long-about =
    Kopiraj oznaku pod drugim imenom

    Kopija zadržava host, folder, oznake i belešku.

command.bookmark.edit.long-about =
    Promeni polja oznake — samo imena

    Polja koja ne navedete zadržavaju vrednost. Prazan `--group` uklanja obeleživač iz foldera; nepoznato ime daje kod 5.

command.bookmark.edit.startup_macro.long-help =
    Makro koji ovaj host pokreće pri povezivanju

    Ime mora postojati u `macro.directory`. Obeleživač čuva makro šifrovan, nikad kao čist tekst.

command.bookmark.restore.long-about =
    Vrati `bookmarks.toml` iz najnovije rezervne kopije koja se još čita

    Zamenjeni fajl ostaje kao `<file>.broken-<time>`. `--from N` bira `bookmarks.toml.N`; rezervna kopija koja se ne može pročitati se odbija (kod 8).

command.bookmark.preset.long-about =
    Preseti sesija — sačuvaj, primeni, ispiši, obriši

    Šablon je imenovani skup podešavanja sesije za nove obeleživače. Šabloni se čuvaju u `presets.toml`.

command.bookmark.preset.save.long-about =
    Sačuvaj podešavanja sesije kao preset

    Beleži podešavanja koja bi taj host koristio.

command.bookmark.preset.apply.long-about =
    Koristi preset za nove sesije

    Utiče samo na obeleživače dodate posle toga.

command.folder.long-about =
    Folderi stabla oznaka — dodaj, obriši, preimenuj, ispiši

    Folder je putanja, na primer `PROD/db`. Folder u kom ima hostova se ne briše.

command.folder.rm.long-about =
    Ukloni folder — i samo prazan

    Folder u kom ima hostova se odbija.

command.known-hosts.long-about =
    Ključevi hostova koje ova mašina zna — ispiši, obriši, dodaj

    Prozor koristi isti `known_hosts` fajl. Globalni fajlovi se samo čitaju, osim ako ih ne navede `--file`.

command.known-hosts.ls.long-about =
    Prikaži zabeležene ključeve hostova

    Bez hosta se prikazuju svi unosi.

command.known-hosts.add.long-about =
    Dodaj ključ hosta, posle poređenja otiska

    Veza se prekida posle razmene ključeva, pa se ne šalju pristupni podaci. Ništa se ne upisuje ako ponuđeni otisak nije jednak `--accept-fingerprint`.

command.known-hosts.add.replace.long-help =
    Zameni unos koji host već ima ključem iste vrste

    Bez ovoga se odbija host koji već ima drugačiji ključ istog tipa.

command.secret.long-about =
    Sačuvani tajni podaci — ispiši, obriši, postavi, otključaj, preuzmi

    Unosi se zovu `v1/user@host:port` (lozinka) i `v1/passphrase:{fingerprint}` (lozinka ključa). Vrednosti se ne ispisuju, osim uz `secret get --reveal`. Tajne se čitaju sa terminala; `--stdin` dozvoljava cev.

command.secret.ls.stdin.long-help =
    Pročitaj master lozinku sa standardnog ulaza umesto sa terminala

    Glavna lozinka je potrebna samo šifrovanom trezoru.

command.secret.unlock.long-about =
    Otvori spremište i reci koji je njegov backend

    Skladište je sistemski privezak za ključeve ili šifrovani fajl trezora, po `secrets.backend`. Otključavanje traje samo za ovu komandu.

command.secret.get.long-about =
    Prikaži vrednost sačuvanog tajnog podatka — samo sa `--reveal`

    Vrednost ide samo na standardni izlaz, pa `--reveal` ne ide uz `--json`. Program koji traži lozinku može umesto toga da koristi `emt askpass`.

command.secret.get.reveal.long-help =
    Prikaži vrednost

    Bez ovoga se komanda odbija (kod 2).

command.ai.long-about =
    AI pomoćnik: ključ, podešavanje, radnje, revizioni dnevnik i fajl profila

    API ključ se čuva u sistemskom privesku za ključeve ili šifrovanom trezoru, nikad u `ai.toml`. Odgovori se ispisuju i nikad ne izvršavaju.

command.ai.key.long-about =
    AI-jev ključ u spremištu poverilnica — postavi, ispiši, obriši

    Ključevi se čitaju sa terminala; `--stdin` dozvoljava cev.

command.ai.key.set.long-about =
    Sačuvaj ključ jednog polja jednog profila

    Ispisuje referencu koju koristi `api_key_ref` profila.

command.ai.test.long-about =
    Proveri AI-jevo podešavanje — profil, model, ključ i adresu

    Javlja da li ključ postoji i da li server odgovara; ključ se nikad ne ispisuje.

command.ai.models.long-about =
    Prikaži modele koje adresa nudi

    Koristi listu modela kompatibilnu sa OpenAI, pa rade i lokalni serveri.

command.ai.explain.long-about =
    Objasni tekst fajla ili standardnog ulaza

    Tekst dolazi iz fajla (`--file` ili argument) ili sa standardnog ulaza (`-`).

command.ai.fix.long-about =
    Predloži popravku greške u fajlu ili na standardnom ulazu

    Predložena komanda se ispisuje za pregled.

command.ai.command.long-about =
    Pretvori zahtev običnim jezikom u komandu i ispiši je

    Uz komandu koja menja sistem ide upozorenje na standardnom izlazu za greške.

command.ai.vision.long-about =
    Pitaj model o fajlu slike

    Prihvataju se PNG, JPEG, GIF i WebP do `ai.image_max_bytes`.

command.ai.audit.long-about =
    Odluke u zapisu revizije — i nikada sadržaj

    Dnevnik je `ai.audit_path`, podrazumevano `<config>/logs/ai-audit.jsonl`. Tekst poslat modelu se ne beleži.

command.ai.check-command.long-about =
    Reci šta MCP pravila za komande misle o komandi, SQL tekstu ili skripti

    Ispisuje `safe`, `destructive`, `deny` ili `unknown` i pravilo iz `ai.mcp.rules.*`. `--sql` ili `--script` određuju kako se tekst čita, `@FILE` ga čita iz fajla. Ništa se ne izvršava.

command.ai.init.long-about =
    Napiši podrazumevani `ai.toml` — i nikada preko fajla koji postoji

    Postojeći fajl se ne prepisuje (kod 8).

command.mcp.long-about =
    MCP server i klijent preko standardnog ulaza i izlaza ili mreže

    `--stdio` pokreće server; svaki poziv prolazi proveru dozvola i upisuje se u revizioni dnevnik. `--url` šalje poruku serveru koji je pokrenuo prozor (`ai.mcp.transport = "listen"`), sa tokenom iz skladišta.

command.vault.long-about =
    Fajl trezora — init, status, passwd, remember, forget

    Trezor čuva pristupne podatke na računarima bez sistemskog priveska za ključeve. Šifrovan je glavnom lozinkom koja se unosi na terminalu.

command.vault.init.long-about =
    Napravi trezor

    Glavna lozinka se traži dvaput. Postojeći trezor se ne zamenjuje.

command.vault.status.long-about =
    Prikaži trezor: gde je, da li postoji i koliko unosa drži

    Za brojanje unosa traži glavnu lozinku; vrednosti se ne prikazuju.

command.vault.passwd.long-about =
    Promeni master lozinku

    Svi unosi se ponovo šifruju i fajl se zamenjuje; rezervna kopija se ne pravi.

command.vault.remember.long-about =
    Zapamti master lozinku na ovom računaru

    Lozinka se čuva zaštićena za vaš korisnički nalog na ovom računaru i komande zatim rade bez pitanja. Svaki program pokrenut pod vašim nalogom može da je otključa.

command.vault.forget.long-about =
    Zaboravi zapamćenu master lozinku

    Sam trezor se ne menja.

command.crash.long-about =
    Fajlovi pada — ispiši, prikaži i nacrt koji ih šalje

    Emuterra upisuje izveštaj kad padne. Ništa se nikuda ne šalje.

command.crash.draft.long-about =
    Prikaži nacrt koji ga šalje

    Nalepite nacrt u prijavu problema ili e-poruku i priložite fajl.

command.update.long-about =
    Ažuriranje — proveri, instaliraj, vrati nazad

    Server za ažuriranja se zadaje u `update.url`; dok je prazan, `check` nikoga ne kontaktira. Preuzimanja se proveravaju prema potpisanom manifestu.

command.launch.long-about =
    Pokreni prozor, primeni pripremljeno ažuriranje ili vrati verziju koja ne uspe da se pokrene

    Argumenti posle `launch` idu prozoru. Ako se nova verzija ugasi pre prvog prikaza, vraća se i pokreće prethodna.

command.key.long-about =
    Privatni ključ jednog hosta — zameni, instaliraj, ključ foldera i status

    Stari ključ se uklanja sa servera tek pošto se prijava novim uspe, a `~/.ssh/config` se ne menja; novi ključ se upisuje u obeleživač.

command.key.rotate.long-about =
    Zameni privatni ključ jednog hosta

    Generiše ključ, dodaje ga na server, proverava drugom vezom, uklanja stari red i prebacuje host na novi ključ.

command.key.rotate.keep_old.long-help =
    Zadrži stari ključ na serveru

    Koristite za ključ koji se deli sa nečim drugim.

command.key.rotate.key_type.long-help =
    Vrsta ključa koji se generiše (`ssh.keygen_type` podrazumevano)

    `ed25519`, `rsa-4096` ili `ecdsa-p256`.

command.key.rotate.key.long-help =
    Na koji ključ host prelazi: `group`, `host` ili fajl ključa

    `group` koristi ključ foldera, `host` pravi ključ samo za ovaj host, a putanja koristi taj privatni ključ. Bez ovoga odlučuju izbor foldera, pa `ssh.key_scope`.

command.key.rotate.remember.long-help =
    Zapamti lozinku koju host traži

    Bez ovoga odlučuju `ssh.password_policy` i `ssh.save_passwords`.

command.key.rotate.stdin.long-help =
    Pročitaj tajne podatke sa standardnog ulaza umesto sa terminala

    Za glavnu lozinku trezora i lozinku hosta.

command.key.install.long-about =
    Instaliraj ključ na host koji koristi lozinku

    Ključ se dodaje u serverov `authorized_keys`, proverava drugom vezom i upisuje u obeleživač; lozinka ostaje važeća. Host koji već ima ključ se odbija; koristite `key rotate`.

command.key.status.long-about =
    Prikaži da li svaki host u folderu bočne trake koristi ključ foldera

    Prikazuju se samo hostovi neposredno u folderu. Menjajte ih pomoću `key install` ili `key rotate`.

command.key.folder.long-about =
    Prikaži ili postavi ključ foldera u bočnoj traci

    Bez opcije se prikazuje trenutni izbor.

command.key.generate.long-about =
    Generiši par ključeva

    Privatni ključ dobija prava `0600`, `.pub` se upisuje pored njega, a postojeći fajl se ne prepisuje. Lozinka ključa se dvaput unosi na terminalu.

command.key.generate.path.long-help =
    Gde se piše privatni ključ

    Ako se ne navede: `~/.ssh/id_<type>`.

command.key.generate.key_type.long-help =
    Vrsta ključa (`ssh.keygen_type` podrazumevano)

    `ed25519`, `rsa-4096` ili `ecdsa-p256`.

command.key.generate.comment.long-help =
    Komentar koji se upisuje u javni ključ

    Ako se ne navede: `user@host` ovog računara.

command.key.generate.no_passphrase.long-help =
    Napiši ključ bez lozinke

    Tada svako ko može da pročita fajl može da koristi ključ.

command.key.remote.about = Ključevi koje server prihvata: prikaz, dodavanje, uklanjanje
command.key.remote.list.about = Prikaži ključeve koje host prihvata
command.key.remote.list.host.help = Host — alias iz ssh konfiguracije
command.key.remote.list.group.help = Pun put fascikle: svaki host u njoj i njenim potfasciklama
command.key.remote.list.user.help = Drugi nalog (potrebna je veza kao root)
command.key.remote.list.all_users.help = Svaki nalog servera (potrebna je veza kao root)
command.key.remote.list.stdin.help = Čitaj tajne sa standardnog ulaza umesto sa terminala
command.key.remote.add.about = Dodaj javni ključ na host
command.key.remote.add.host.help = Host — alias iz ssh konfiguracije
command.key.remote.add.group.help = Pun put fascikle: dodaj na svaki host u njoj i njenim potfasciklama
command.key.remote.add.key.help = Datoteka javnog ključa
command.key.remote.add.vault.help = Ključ ove mašine, po imenu (`<ime>.pub` pored ssh konfiguracije)
command.key.remote.add.line.help = Sam red javnog ključa
command.key.remote.add.options.help = Opcije za red ključa, na primer `from="192.0.2.0/24"`
command.key.remote.add.user.help = Drugi nalog (potrebna je veza kao root)
command.key.remote.add.dry_run.help = Prikaži šta bi se desilo i ništa ne menjaj
command.key.remote.add.stdin.help = Čitaj tajne sa standardnog ulaza umesto sa terminala
command.key.remote.remove.about = Ukloni ključ sa hosta, po otisku
command.key.remote.remove.host.help = Host — alias iz ssh konfiguracije
command.key.remote.remove.group.help = Pun put fascikle: ukloni sa svakog hosta u njoj i njenim potfasciklama
command.key.remote.remove.fingerprint.help = Otisak ključa, `SHA256:...` (ponovi za više ključeva)
command.key.remote.remove.user.help = Drugi nalog (potrebna je veza kao root)
command.key.remote.remove.allow_empty.help = Dozvoli uklanjanje poslednjeg ključa naloga kao koji si povezan
command.key.remote.remove.dry_run.help = Prikaži šta bi se desilo i ništa ne menjaj
command.key.remote.remove.stdin.help = Čitaj tajne sa standardnog ulaza umesto sa terminala
    Pročitaj lozinku sa standardnog ulaza umesto sa terminala

    Cev je skripta, a standardni ulaz skripte je obično izlaz nečeg drugog — pa se cev čita samo kad čovek to kaže.
command.syntax.long-about =
    Sintaksa korisnika — ispiši, uvezi, izvezi

    Osam mesta, od `custom-1` do `custom-8`, drži `.msyn` fajlove u folderu `syntax/` pored `settings.toml`.

command.syntax.import.long-about =
    Uvezi `.msyn` fajl u korisničko mesto

    Fajl koji se ne može pročitati se odbija i ništa se ne upisuje.

command.macro.long-about =
    Makroi — ispiši, prikaži, obriši, uvezi, izvezi, proveri, pokreni

    Koristi iste fajlove kao kartica Makroi. `check` odbija pozive nepostojećih makroa, petlje i lance dublje od `macro.max_call_depth`; `play` traži pokrenut prozor (bez njega kod 9).

command.macro.play.long-about =
    Pokreni makro u aktivnom prozoru

    Pušta se na aktivnoj kartici ili na `--tab ID` (vidi `emt tabs`).

command.tunnel.long-about =
    Tuneli — ispiši, dodaj, obriši, pokreni, status

    Prosleđivanja se pišu kao u OpenSSH-u: `[bind:]port:host:hostport` za `-L` i `-R`, `[bind:]port` za `-D`. `start` radi u prvom planu do Ctrl+C. Adresa van loopback-a traži `--expose`; zauzet port daje kod 7.

command.put.long-about =
    Pošalji fajlove na host — `emt put LOCAL... HOST:REMOTE`

    Poslednji argument je `HOST:REMOTE`; folderi se kopiraju celi. Napredak ide na standardni izlaz za greške, a rezultat na standardni izlaz.

command.put.verify.long-help =
    Do koje mere se fajl proverava

    `off`, `length`, `remote-hash`, `local` ili `full`. Bez vrednosti se koristi `transfer.verify`.

command.put.parallel.long-help =
    Koliko fajlova istovremeno ide

    Samo za ovo pokretanje; zamenjuje `transfer.parallel_files` i `transfer.max_files`.

command.get.long-about =
    Preuzmi fajlove sa hosta — `emt get HOST:REMOTE... LOCAL`

    Poslednji argument je lokalni folder; udaljeni folderi se kopiraju celi. Napredak ide na standardni izlaz za greške.

command.transfer.long-about =
    Red — ispiši, pauziraj, nastavi, otkaži

    Radi sa dnevnikom prenosa: `resume` izvršava pauzirane prenose u ovom procesu.

command.transfer.ls.long-about =
    Prikaži prenose koje red zna

    Id je putanja fajla; prihvataju ga `pause`, `cancel` i `resume`.

command.transfer.pause.long-about =
    Pauziraj prenos

    Pauziran prenos se ne pokreće ponovo posle restarta.

command.transfer.resume.long-about =
    Nastavi pauzirane prenose ovde

    Završeni delovi se zadržavaju. Izvor koji se u međuvremenu promenio se ne nastavlja.

command.transfer.cancel.long-about =
    Otkaži prenos

    Delimični fajl se briše, a odredište ostaje kakvo je bilo.

command.transfer.rm.long-about =
    Ukloni završen prenos iz dnevnika

    Samo završeni, neuspeli ili otkazani prenosi; aktivan prvo otkažite.

command.transfer.clear.long-about =
    Ukloni sve završene i otkazane prenose iz dnevnika

    Neuspeli prenosi ostaju.

command.transfer.sweep.long-about =
    Ukloni delimične fajlove koje su prenosi ostavili

    Uklanja `.emuterra-part-*` fajlove završenih, neuspelih ili otkazanih prenosa iz dnevnika.

command.sftp.long-about =
    Pregledaj host preko SFTP-a — REPL ili jedna komanda

    Bez komande čita po jednu komandu u redu: `ls`, `cd`, `lcd`, `pwd`, `get`, `put`, `mkdir`, `rm`, `rmdir`, `mv`, `cp`, `touch`, `chmod`, `stat`, `ln -s`, `readlink`, `df`. `--batch FILE` staje na prvoj grešci.

command.sftp.command.long-help =
    Komanda koja se izvršava i njene argumente

    Sve posle hosta pripada komandi, uključujući opcije.

command.sftp.scp.long-help =
    Koristi SCP umesto SFTP-a u ovoj sesiji

    Bez ovoga odlučuju obeleživač i `sftp.mode`. SCP ne može da nastavi prenos i proverava samo veličinu.

command.diff.long-about =
    Uporedi dva foldera — a sa `--text`, dva fajla

    Ništa se ne menja. Kod 1 znači da postoje razlike.

command.sync.long-about =
    Kopiraj folder — jednosmerno, sa izvora na odredište

    Odredište se usklađuje sa izvorom. Bez `--delete` ništa se ne briše; `--dry-run` samo ispisuje plan.

command.edit.long-about =
    Izmeni fajl na hostu — `emt edit HOST:PATH [--editor PROG]`

    Privatna lokalna kopija se otvara u uređivaču (`sftp.editor` ili `--editor`) i svako čuvanje se šalje na server. Ako je fajl na serveru u međuvremenu izmenjen, bira se: prepiši, sačuvaj kao ili odbaci.

command.keybinds.long-about =
    Tabela radnji koje se mogu vezati — ispiši

    Ista tabela koju koristi prozor.

command.keybinds.list.long-about =
    Prikaži svaku radnju koja se može vezati, sa nizom koji važi

    Prikazuje radnju, ključ podešavanja, trenutnu i podrazumevanu kombinaciju, kontekst i izvor.

command.keybinds.export.long-about =
    Napiši tipke vezivanja u fajl, u obliku `settings.toml`

    Bez fajla ispisuje na standardni izlaz.

command.keybinds.import.long-about =
    Pročitaj tipke vezivanja iz fajla u podešavanja

    Svaki unos se prvo proverava; ako je i jedan neispravan, ništa se ne upisuje.

command.exec.long-about =
    Pokreni komandu na hostu — `emt exec HOST [-- CMD…]`

    Standardni ulaz, izlaz i greške povezani su sa udaljenom komandom i vraća se njen izlazni kod. Rade OpenSSH opcije `-p`, `-l`, `-i`, `-F`, `-J` i `-o` (`cli.ssh_compat`); `-L`, `-R` i `-D` prosleđuju portove dok komanda radi.

command.ssh.long-about =
    Otvori sesiju na hostu — `emt ssh HOST [CMD…]`

    Rade OpenSSH opcije `-p`, `-l`, `-i`, `-F`, `-J`, `-o`, `-t`, `-tt`, `-T` i `-N` (`-N` traži prosleđivanje: `-L`, `-R` ili `-D`). Postoje i `--record FILE`, `--headless` i `--gui`.

command.run.long-about =
    Pokreni jednu komandu na mnogo hostova — grupa, upit ili spisak

    Hostove birajte alijasom, `--group`, `--filter` ili `--targets`; `%h %u %p %n %d %%` se popunjavaju po hostu. Nikad ne postavlja pitanja: host bez sačuvane lozinke ne uspeva samo u svom redu. Kodovi: 0 sve uspelo, 1 neki host nije, 2 upotreba, 5 nema hostova, 130 prekinuto.

command.run.aliases.long-help =
    Hostovi, po aliasu

    Koristite samo jedno: ovu listu, `--group`, `--filter` ili `--targets`.

command.run.jump_host.long-help =
    Skok-host (`-J`)

    Za ovo pokretanje zamenjuje `ProxyJump` svakog hosta.

command.run.parallel.long-help =
    Koliko hostova radi istovremeno

    Podrazumevano `parallel.default_parallel`.

command.run.timeout.long-help =
    Koliko sekundi jedan host može trajati

    `0` znači bez ograničenja. Podrazumevano `--timeout`, pa `parallel.default_timeout_ms`.

command.run.kill_on_failure.long-help =
    Zaustavi hostove u redu i one koji rade pri prvom neuspehu

    Isto kao `parallel.kill_on_failure`, za ovo pokretanje.

command.run.command.long-help =
    Komanda, posle `--`

    Jedan red, koji tumači ljuska servera.

command.serial.long-about =
    Serijska konzola — `ls`, `open`, `send`, `recv`

    `open` povezuje terminal sa portom ili sačuvanim serijskim profilom; `send` i `recv` su za skripte. Ako je zadat, `serial.ports` zamenjuje otkrivene portove.

command.serial.open.long-about =
    Prikači terminal na port ili na sačuvani serijski profil

    Otkucajte `~.` u novom redu da biste prekinuli vezu.

command.serial.send.long-about =
    Piši bajtove fajla u port, kakvi jesu

    Bajtovi se šalju neizmenjeni.

command.serial.recv.long-about =
    Čitaj sa porta i piši bajtove na standardni izlaz

    Čita do Ctrl+C osim ako je zadato `--until` ili `--timeout`.

command.doctor.long-about =
    reci šta je ova instalacija — build, putanje i podešavanja

    Prikazuje verziju, prikazivač, skladište pristupnih podataka i putanje programa, uz oznaku onih koje nedostaju. Putanje su relativne u odnosu na vaš home folder.

command.askpass.long-about =
    Odgovori na pitanje koje postavlja drugi program — protokol `SSH_ASKPASS`

    Usmerite `SSH_ASKPASS` na skriptu koja pokreće `emt askpass "$1"` i `ssh` će pitati preko prozora Emuterra, ili na terminalu ako prozor ne radi. Odgovor ide samo na standardni izlaz. `SSH_ASKPASS_PROMPT=confirm` postavlja pitanje da/ne (kod 0 da, 1 ne).

command.shell-integration.long-about =
    Integracija sa shellom — status, ispiši, instaliraj, ukloni

    Lokalna ljuska učitava integraciju bez izmene vaših fajlova. `install` prikazuje razliku i pravi kopiju rc fajla, a upisuje samo uz `--yes`. Za udaljene hostove `print` daje isečak koji sami dodajete.

command.paste-check.long-about =
    Analiziraj nalepanje — ista analiza koju prozor radi pre nego što se rizično nalepanje potvrdi

    Čita fajl ili standardni ulaz sa `-`. Kod 0 znači da ništa nije nađeno, 1 da jeste. To je pomoć pri upozoravanju, ne bezbednosna granica.

command.completions.long-about =
    Skripta za dopunu u shellu — bash, zsh, fish ili PowerShell

    Učitajte sa `eval "$(emt completions bash)"` (ili `zsh`), `emt completions fish | source` ili `emt completions powershell | Out-String | Invoke-Expression`. Ne radi kad je `cli.completions` isključeno.

command.docs.long-about =
    Korisnički vodič, van mreže — `emt docs [TOPIC]`

    Bez teme prikazuje listu strana; uz temu ispisuje stranu. Vodič je ugrađen u program, pa mreža nije potrebna.

command.shim.long-about =
    Omotač za `ssh` — ispiše se, nikada se ne piše na disk

    Omotač čini da `ssh` otvara sesije preko programa Emuterra. Ništa se ne menja: ispisani tekst sami dodajte u profil ljuske.

command.open.long-about =
    Otvori karticu u aktivnom prozoru — `emt open HOST…`

    Hostovi su alijasi iz ssh konfiguracije. Ako prozor ne radi, `cli.open_spawns` ga pokreće; inače je kod 9.

command.broadcast.long-about =
    Piši tekst u panele aktivnog prozora

    `--all` upisuje u sve panele, `--tab ID` u panele jedne kartice. Ctrl+C ide samo u panel u fokusu.

command.daemon.long-about =
    Pokreni prozor i odvoji se

    Dostupna je samo opcija `--background`; za sesiju u prvom planu koristite `emt ssh`.

# The sync panel. The two folders are the subject; the source and destination fields
# below name which is which.
sync-panel.title = Sinhronizacija dva foldera
sync-panel.source = Izvorni folder
sync-panel.destination = Odredišni folder
sync-panel.plan = Plan
sync-panel.no-plan = Dva foldera još nisu upoređena.
sync-panel.delete-extras = Ukloni fajlove koji su samo na odredištu
sync-panel.compare = Uporedi
sync-panel.run = Pokreni
sync-panel.conflict = Vrste se razlikuju — ništa nije urađeno.
sync-panel.no-source = Izvorni folder je potreban.
sync-panel.no-destination = Odredišni folder je potreban.
sync-panel.plan-not-shown = Plan mora biti prikazan pre nego što se nešto upiše.
sync-panel.done = { $copied } kopirano, { $removed } obrisano.
diff-view.title = Poređenje kao tekst
diff-view.left = Levo
diff-view.right = Desno
diff-view.equal = Dva fajla su ista.
sync-panel.plan-summary = { $copied } za kopiranje, { $removed } za uklanjanje
sync-panel.compare-text = Uporedi kao tekst…
sync-panel.no-pair = Taj red nema par fajlova za poređenje.
sync-panel.session-gone = Sesije ovog foldera više nema; ništa nije upoređeno ni promenjeno.
file-ops.session-gone = Sesije iz koje je ovo zatraženo više nema; ništa nije urađeno.
file-ops.on-host = Na hostu { $host }
sync-panel.no-remote = Nema servera kojem bi ovaj panel mogao da se obrati.
sync-panel.comparing = Upoređuje se sa serverom…
sync-panel.running = Kopira se na server…
drop.local-pane = Ovaj panel je lokalni shell — nema čemu da se pošalje.
drop.no-pane = Nema panela na koji bi se fajl spustio.
drop.missing = Fajla nema.
drop.bad-name = Ime fajla ne može da se koristi kao ime na serveru.
drop.bad-directory = Folder ne može da se koristi: mora biti apsolutna putanja bez "..".
drop.ask-folder = Panel ne zna gde je — folder se pita.
drop.uploading = "{ $name }" se šalje.
drop.progress = "{ $name }" — { $done } od { $total } bajtova.
drop.uploaded = "{ $name }" je na serveru.
drop.failed = Slanje nije uspelo: { $reason }
drop.no-remote = Ova sesija nema server na koji bi se slalo.
drop.path-written-one = { $count } putanja je upisana u liniju shella — ništa se ne izvršava dok ne pritisnete Enter.
drop.path-written-few = { $count } putanje su upisane u liniju shella — ništa se ne izvršava dok ne pritisnete Enter.
drop.path-written-many = { $count } putanja je upisano u liniju shella — ništa se ne izvršava dok ne pritisnete Enter.
drop.control-name = Ime fajla drži kontrolni znak — ništa nije upisano u shell.
drop.folder.title = Otpremanje u folder
drop.folder.asked = Panel ne zna gde je. Gde da ide "{ $name }"?
# Jedno prevlačenje ima jedan odredišni folder, pa se skup spuštenih fajlova pita
# **jednom**: red kaže koliko fajlova jedan odgovor nosi. Za **jedan** fajl se i
# dalje pita po imenu — gore.
drop.folder.asked-set-one = Panel ne zna gde je. Gde da ide { $count } prevučeni fajl?
drop.folder.asked-set-few = Panel ne zna gde je. Gde da idu { $count } prevučena fajla?
drop.folder.asked-set-many = Panel ne zna gde je. Gde da ide { $count } prevučenih fajlova?
# Rečenica u traci za spuštanje koje nosi skup: jedan plan, jedna rečenica i broj
# fajlova koji je osoba spustila.
drop.uploading-set-one = Šalje se { $count } prevučeni fajl.
drop.uploading-set-few = Šalju se { $count } prevučena fajla.
drop.uploading-set-many = Šalje se { $count } prevučenih fajlova.
drop.folder.label = Folder na serveru
# The **preview** of a drop: what the drag under the pointer will do when it is
# released. The rows are **counted** — the drag carries a set, and the set is
# counted the catalogue's way.
drop.preview.insert-one = Ubaci { $count } putanju fajla
drop.preview.insert-few = Ubaci { $count } putanke fajlova
drop.preview.insert-many = Ubaci { $count } putanki fajlova
drop.preview.upload-one = Otpremi { $count } fajl na { $target }
drop.preview.upload-few = Otpremi { $count } fajla na { $target }
drop.preview.upload-many = Otpremi { $count } fajlova na { $target }
drop.preview.ask-folder = Folder se pita kada se fajl otpusti.

# The layout file.
layout.placeholder = { $host } — nije povezano. Pritisnite Enter ili kliknite da se povežete.

# The copy mode.
#
# The mode's keys are vi's and they live in one `const` table
# (`crates/emuterra-ui/src/copy_mode.rs`); the sentences a person reads are
# here, and the help window reads them with `tr!`.
copy-mode.heading = Režim kopiranja
copy-mode.enter = ulazi u režim kopiranja
copy-mode.note = režim kopiranja — "y" kopira, "q" ili "Esc" izlazi
copy-mode.left = režim kopiranja je napušten
copy-mode.off = Režim kopiranja je isključen (terminal.copy_mode_keys)
copy-mode.move-char = pomeranje za jedan znak ili jedan red
copy-mode.move-word = pomeranje za jednu reč (slova, brojevi i _)
copy-mode.move-word-big = pomeranje za jednu reč (sve što nije razmak)
copy-mode.line-start = početak reda, njegov prvi znak, njegov poslednji
copy-mode.screen = vrh, sredina i dno ekrana
copy-mode.buffer-start = najstariji red bafera
copy-mode.buffer-end = najnoviji red bafera
copy-mode.half-page = pola stranice gore i dole
copy-mode.page = cela stranica gore i dole
copy-mode.select-stream = bira niz teksta
copy-mode.select-line = bira cele redove
copy-mode.select-block = bira pravougaonik
copy-mode.yank = kopira izbor i izlazi iz režima kopiranja
copy-mode.search = traži napred i nazad
copy-mode.match = sledeće i prethodno poklapanje
copy-mode.leave = izlazi iz režima kopiranja bez kopiranja

# The Settings page's row names, one per key of the schema. The id is the schema
# key with its dots replaced by dashes: `ui.dark_title_bar` is
# `settings-label-ui-dark_title_bar`.
#
# The **catalogue is the source of a setting's name** — the schema key is not.
# The description under the name is the schema's own `Spec.doc`, so only the
# name lives here. A key with no entry here still gets a readable name built
# mechanically from its last segment (`crates/emuterra-ui/src/setting_labels.rs`),
# so a key added tomorrow is never shown raw and never shows nothing.

# general
settings-label-general-confirm_close_with_sessions = Potvrdi zatvaranje kada ima otvorenih sesija
settings-label-general-restore_layout_on_start = Vrati poslednji raspored pri pokretanju
settings-label-general-start_tab = Kartica koja se otvara pri pokretanju
settings-label-general-single_instance = Šta radi drugi primerak programa
settings-label-general-restore_connect = Sam poveži vraćenu host sesiju
settings-label-general-lock_wait_ms = Koliko upis podešavanja čeka na zaključavanje
settings-label-general-lock_stale_ms = Kada se preuzima zaključavanje drugog pisca

# bookmarks
settings-label-bookmarks-backup_count = Koliko rezervnih kopija bookmarka se čuva

# export
settings-label-export-default_format = Podrazumevani format izvoza
settings-label-export-mremoteng_kdf_iterations = Broj iteracija ključa pri mRemoteNG izvozu
settings-label-export-min_passphrase_len = Najkraća lozinka (fraza) koju izvoz prihvata

# ui
settings-label-ui-theme = Tema
settings-label-ui-language = Jezik
settings-label-ui-show_help = Prikaži pomoćni tekst
settings-label-ui-dark_title_bar = Tamna naslovna traka
settings-label-ui-screen_reader = Podrška za čitač ekrana
settings-label-ui-ui_scale = Razmera interfejsa
settings-label-ui-dpi_aware = Prati razmeru ekrana
settings-label-ui-follow_high_contrast = Prati visoki kontrast Windowsa
settings-label-ui-renderer = Iscrtavač
settings-label-ui-sidebar_width = Širina bočne trake
settings-label-ui-display_backend = Pozadinski sloj prikaza
settings-label-ui-home_tab = Prikaži početnu karticu
settings-label-ui-background_activity = Označi aktivnost kartica u pozadini
settings-label-ui-overlay_key = Taster za prikaz vremena iscrtavanja
settings-label-ui-session_browser_key = Taster za pregled sesija
settings-label-ui-sidebar_toggle_key = Taster za skrivanje bočne trake
settings-label-ui-tooltip_delay_ms = Kašnjenje opisa
settings-label-ui-search_key = Taster za pretragu
settings-label-ui-help_key = Taster za pomoć
settings-label-ui-quick_connect_key = Taster za brzo povezivanje
settings-label-ui-parallel_key = Taster za paralelno izvršavanje
settings-label-ui-tunnels_key = Taster za tunele
settings-label-ui-reload_ssh_config_key = Taster za ponovo učitavanje SSH-a
settings-label-ui-command_palette_key = Taster za paletu komandi
settings-label-ui-menu_bar_key = Taster za traku menija
settings-label-ui-focus_region_key = Taster za prelaz fokusa na sledeću oblast
settings-label-ui-focus_region_back_key = Taster za prelaz fokusa na prethodnu oblast
settings-label-ui-search_max_rows = Broj redova istorije za pretragu
settings-label-ui-search_regex = Obrazac pretrage je regularni izraz
settings-label-ui-search_case_sensitive = Pretraga razlikuje velika i mala slova
settings-label-ui-search_block_rows = Redova po kadru pretrage
settings-label-ui-filter_max_rows = Najviše rezultata filtera
settings-label-ui-split_min_cols = Najmanja širina panela u kolonama
settings-label-ui-split_min_rows = Najmanja visina panela u redovima
settings-label-ui-layout_save_debounce_ms = Kašnjenje pre upisa rasporeda
settings-label-ui-dialog_list_rows = Redova u listi dijaloga
settings-label-ui-note_ms = Koliko traje poruka u statusu
settings-label-ui-rss_log_seconds = Interval upisa potrošnje memorije
settings-label-ui-animation_ms = Trajanje animacije
settings-label-ui-show_unsupported_algo_banner = Upozori kada server nudi zastarele algoritme
settings-label-ui-spacing_unit = Jedinica rastojanja
settings-label-ui-density = Gustina
settings-label-ui-type_scale = Veličine slova
settings-label-ui-font_weights = Težine slova
settings-label-ui-focus_ring = Uvek prikaži prsten fokusa
settings-label-ui-focus_ring_px = Debljina prstena fokusa
settings-label-ui-border_units = Debljina ivice panela
settings-label-ui-corner_radius = Zaobljenje ugla panela
settings-label-ui-double_click_ms = Interval dvoklika
settings-label-ui-toolbar_icon_px = Veličina ikone u alatnoj traci
settings-label-ui-toolbar_label_px = Veličina natpisa u alatnoj traci
settings-label-ui-small_icon_px = Veličina male ikone
settings-label-ui-side_tab_icon_px = Veličina ikone bočne kartice
settings-label-ui-tree_icon_px = Veličina ikone u stablu sesija
settings-label-ui-side_tab_width = Širina trake bočnih kartica
settings-label-ui-splitter_hit_px = Širina hvatanja razdelnika
settings-label-ui-scrollbar_width = Širina trake za pomeranje
settings-label-ui-sidebar_max_fraction = Najveći deo prozora koji bočna traka sme da zauzme
settings-label-ui-sidebar_collapsed = Počni sa skupljenom bočnom trakom
settings-label-ui-sidebar_auto_collapse = Automatski sklopi bočnu traku kada je prozor uzak
settings-label-ui-sidebar_source = Odakle bočna traka čita hostove
settings-label-ui-sidebar_sort = Redosled bočne trake
settings-label-ui-sidebar_folders_first = Fascikle iznad hostova
settings-label-ui-sidebar_filter_mode = Način filtriranja u bočnoj traci
settings-label-ui-sidebar_import_offered = Ponuđen je jednokratni uvoz
settings-label-ui-onboarding_started = Vodič prvog pokretanja je započet
settings-label-ui-onboarding_do_not_show = Automatski sakrij vodič prvog pokretanja
settings-label-ui-onboarding_import_hosts_done = Korak uvoza hostova je završen
settings-label-ui-onboarding_connect_done = Korak povezivanja je završen
settings-label-ui-onboarding_find_files_done = Korak pronalaženja fajlova je završen
settings-label-ui-recent_connections = Prikaži nedavne veze na početnoj stranici
settings-label-ui-password_reveal_s = Koliko dugo otkrivena lozinka ostaje vidljiva
settings-label-ui-menu_bar_height = Visina trake menija
settings-label-ui-toolbar_height = Visina alatne trake
settings-label-ui-quick_connect_height = Visina trake za brzo povezivanje
settings-label-ui-tab_bar_height = Visina trake kartica
settings-label-ui-status_bar_height = Visina statusne trake
settings-label-ui-tree_row_height = Visina reda u stablu sesija
settings-label-ui-tree_indent = Uvlačenje stabla sesija
settings-label-ui-tree_badges = Prikaži oznake hostova u stablu sesija
settings-label-ui-tree_badges_max = Oznaka pre nego što se sažmu
settings-label-ui-chrome_font_pt = Veličina slova interfejsa
settings-label-ui-text_gamma = Gama teksta interfejsa
settings-label-ui-tree_visible_rows = Redova stabla sesija u prikazu
settings-label-ui-quick_connect_bg = Pozadina brzog povezivanja
settings-label-ui-tab_active_bg = Pozadina aktivne kartice
settings-label-ui-status_date_bg = Pozadina datuma u statusu
settings-label-ui-status_time_bg = Pozadina sata u statusu
settings-label-ui-status_path_bg = Pozadina putanje u statusu
settings-label-ui-font_family = Porodica slova interfejsa
settings-label-ui-text_on_accent = Tekst na boji isticanja
settings-label-ui-accent = Boja isticanja

# terminal
settings-label-terminal-font_family = Porodica slova terminala
settings-label-terminal-font_fallback = Rezervni fontovi terminala
settings-label-terminal-font_size = Veličina slova terminala
settings-label-terminal-px_per_pt = Tačke ekrana po tipografskoj tački
settings-label-terminal-atlas_dim = Veličina atlasa slova
settings-label-terminal-line_height = Visina reda
settings-label-terminal-cell_aspect_ratio = Odnos stranica ćelije
settings-label-terminal-padding_px = Unutrašnji okvir terminala
settings-label-terminal-subpixel_steps = Koraka potpikselnog postavljanja
settings-label-terminal-fallback_advance_em = Širina rezervnog znaka
settings-label-terminal-scrollback_lines = Dužina istorije
settings-label-terminal-scrollback_spill_lines = Redova u memoriji pre prelivanja na disk
settings-label-terminal-scrollback_hot_lines = Najnovijih redova ostaje nekompresovano
settings-label-terminal-shell_marks_max = Najviše redova sa oznakom ljuske
settings-label-terminal-scrollback_block_lines = Redova u jednom kompresovanom bloku
settings-label-terminal-scrollback_spill_dir = Folder fajla prelivanja
settings-label-terminal-scroll_on_output = Pomeraj pri izlazu samo kada si na dnu
settings-label-terminal-scroll_on_keystroke = Vrati se na dno pri kucanju
settings-label-terminal-scrollbar = Kada se crta traka za pomeranje
settings-label-terminal-scrollbar_fade_ms = Kašnjenje nestajanja trake za pomeranje
settings-label-terminal-cursor_style = Izgled kursora
settings-label-terminal-cursor_blink_ms = Period treptanja kursora
settings-label-terminal-copy_on_select = Kopiraj kada se tekst označi
settings-label-terminal-paste_checks = Provere pre umetanja
settings-label-terminal-paste_confirm_risky = Pitaj pre rizičnog umetanja
settings-label-terminal-paste_default_button = Podrazumevano dugme pitanja o lepljenju
settings-label-terminal-mouse_reporting = Dozvoli programima da čitaju miš
settings-label-terminal-mouse_bypass_modifier = Taster koji vraća miš prozoru
settings-label-terminal-mouse_motion_max_hz = Pomeraja miša u sekundi
settings-label-terminal-alt_scroll = Točkić pomera program preko celog ekrana
settings-label-terminal-focus_reporting = Javi programima kada prozor dobije fokus
settings-label-terminal-bell = Šta radi zvono
settings-label-terminal-shell_login = Pokreni ljusku kao prijavnu ljusku
settings-label-terminal-shell_integration = Integracija sa ljuskom
settings-label-terminal-max_fps = Ograničenje broja kadrova
settings-label-terminal-quit_key = Taster za izlaz
settings-label-terminal-italic_slant = Nagib kurziva
settings-label-terminal-bold_offset_px = Pomeraj podebljanja
settings-label-terminal-underline_offset_px = Položaj podvlačenja
settings-label-terminal-decor_thickness_px = Debljina podvlačenja
settings-label-terminal-text_gamma = Gama teksta terminala
settings-label-terminal-text_gamma_2x = Gama teksta terminala na dvostrukoj veličini
settings-label-terminal-text_gamma_inverted = Gama teksta terminala, tamno na svetlom
settings-label-terminal-text_gamma_inverted_2x = Gama teksta terminala na dvostrukoj veličini, tamno na svetlom
settings-label-terminal-text_contrast = Kontrast teksta terminala
settings-label-terminal-close_tab_key = Taster za zatvaranje kartice
settings-label-terminal-max_sequence_len = Najduža prihvaćena kontrolna sekvenca
settings-label-terminal-grapheme_clustering = Grupisanje grafema
settings-label-terminal-osc_colors = Šta program sme da radi sa paletom
settings-label-terminal-hyperlinks = Prati linkove koje program otvara
settings-label-terminal-hyperlink_table_max = Linkova zapamćenih po sesiji
settings-label-terminal-cwd_tracking = Prati radni folder programa
settings-label-terminal-osc52_max_bytes = Najveći upis u clipboard iz programa
settings-label-terminal-osc52_require_confirm = Pitaj pre nego program piše u clipboard
settings-label-terminal-osc52_allow_read = Dozvoli programu da čita clipboard
settings-label-terminal-copy_max_bytes = Najveće kopiranje bez pitanja
settings-label-terminal-reflow_budget_ms = Vreme za ponovno prelamanje istorije
settings-label-terminal-double_click_word_chars = Znaci koje dvoklik tretira kao jednu reč
settings-label-terminal-selection_drag = Šta obično prevlačenje bira
settings-label-terminal-copy_mode_keys = Režim kopiranja
settings-label-terminal-copy_mode_key = Taster režima kopiranja
settings-label-terminal-right_click_action = Radnja desnog klika
settings-label-terminal-middle_click = Radnja srednjeg klika
settings-label-terminal-wheel_lines = Redova po zubu točkića
settings-label-terminal-wheel_multiplier = Množilac točkića
settings-label-terminal-font_zoom_step = Korak zumiranja
settings-label-terminal-min_font_size = Najmanja veličina slova
settings-label-terminal-max_font_size = Najveća veličina slova
settings-label-terminal-zoom_in_key = Taster za uvećanje
settings-label-terminal-zoom_out_key = Taster za umanjenje
settings-label-terminal-zoom_reset_key = Taster za vraćanje zuma
settings-label-terminal-split_vertical_key = Taster za podelu jedan pored drugog
settings-label-terminal-split_horizontal_key = Taster za podelu jedan iznad drugog
settings-label-terminal-broadcast_key = Taster za slanje u sve panele
settings-label-terminal-new_tab_key = Taster za novu karticu
settings-label-terminal-next_tab_key = Taster za sledeću karticu
settings-label-terminal-prev_tab_key = Taster za prethodnu karticu
settings-label-terminal-next_pane_key = Taster za sledeći panel
settings-label-terminal-prev_pane_key = Taster za prethodni panel
settings-label-terminal-swap_pane_next_key = Taster za pomeranje panela napred
settings-label-terminal-swap_pane_prev_key = Taster za pomeranje panela nazad
settings-label-terminal-new_window_key = Taster za nov prozor
settings-label-terminal-detach_pane_key = Taster za izdvajanje panela
settings-label-terminal-paste_key = Taster za umetanje
settings-label-terminal-copy_key = Taster za kopiranje
settings-label-terminal-select_all_key = Taster za izbor svega
settings-label-terminal-select_to_line_start_key = Taster za izbor do početka reda
settings-label-terminal-select_to_line_end_key = Taster za izbor do kraja reda
settings-label-terminal-clear_scrollback_key = Taster za brisanje istorije
settings-label-terminal-prev_prompt_key = Taster za prethodni prompt
settings-label-terminal-next_prompt_key = Taster za sledeći prompt
settings-label-terminal-rerun_key = Taster za ponovno izvršavanje komande
settings-label-terminal-mark_prompt_key = Taster za označavanje prompta
settings-label-terminal-clipboard_timeout_ms = Vreme čekanja na čitanje clipboarda
settings-label-terminal-clipboard_clear_s = Koliko kopirana lozinka ostaje u clipboardu
settings-label-terminal-underlines = Koje podvlake terminal crta
settings-label-terminal-palette = Paleta boja
settings-label-terminal-foreground = Podrazumevana boja teksta
settings-label-terminal-background = Podrazumevana boja pozadine
settings-label-terminal-cursor_color = Boja kursora
settings-label-terminal-search_current = Boja trenutnog pogotka pretrage
settings-label-terminal-search_match = Boja ostalih pogodaka pretrage
settings-label-terminal-bold_is_bright = Podebljan tekst koristi svetle boje
settings-label-terminal-syntax_on_alt_screen = Istakni program preko celog ekrana
settings-label-terminal-syntax_overrides_colors = Isticanje menja boje koje je program sam postavio
settings-label-terminal-syntax_skip_first_line = Prvi red ostaje bez isticanja
settings-label-terminal-syntax = Isticanje sintakse
settings-label-terminal-url_underline = Podvuci linkove koje isticanje nađe
settings-label-terminal-url_allow_file = Otvaraj file: veze
settings-label-terminal-url_open_modifier = Taster koji otvara link

# ssh
settings-label-ssh-save_passwords = Pamti lozinke
settings-label-ssh-offer_save_typed = Ponudi čuvanje unetih SSH komandi
typed-ssh-offer.title = Sačuvati { $host } kao sesiju?
typed-ssh-offer.explanation = Sačuvati ovu uspešnu SSH vezu na listi hostova?
typed-ssh-offer.password-explanation = Sačuvati sesiju i uhvaćenu lozinku u trezoru?
typed-ssh-offer.save = Sačuvaj
typed-ssh-offer.not-now = Ne sada
typed-ssh-offer.never = Nikad za ovaj host
settings-label-ssh-password_policy = Kada se traži lozinka
settings-label-ssh-max_auth_attempts = Najviše pokušaja prijave
settings-label-ssh-password_cache_idle_s = Koliko neiskorišćena lozinka ostaje u memoriji
settings-label-ssh-connect_timeout_ms = Vreme čekanja na vezu
settings-label-ssh-connection_attempts = Pokušaji povezivanja
settings-label-ssh-reconnect_base_ms = Prvo čekanje pre ponovnog povezivanja
settings-label-ssh-reconnect_max_ms = Najduže čekanje pre ponovnog povezivanja
settings-label-ssh-keepalive_interval_secs = Interval održavanja veze
settings-label-ssh-keepalive_retries = Ponavljanja održavanja veze
settings-label-ssh-allow_legacy_algorithms_per_host = Dozvoli zastarele algoritme po hostu
settings-label-ssh-legacy_algorithms = Nudi zastarele algoritme
settings-label-ssh-host_key_changed = Kada se ključ hosta promeni
settings-label-ssh-accept_and_log_hosts = Hostovi koji smeju da prihvate promenjen ključ
settings-label-ssh-forward_agent = Prosleđuj SSH agenta
settings-label-ssh-x11_forwarding = X11 prosleđivanje
settings-label-ssh-channel_window_size = Veličina prozora kanala
settings-label-ssh-io_chunk_bytes = Veličina bloka za čitanje i pisanje
settings-label-ssh-kbdint-max_exchanges = Najviše razmena keyboard-interactive
settings-label-ssh-kbdint-max_prompts = Pitanja po razmeni
settings-label-ssh-kbdint-max_prompt_len = Najduže pitanje
settings-label-ssh-kbdint-reuse_saved_password = Koristi sačuvanu lozinku za keyboard-interactive
settings-label-ssh-kbdint-total_timeout_s = Ukupno vreme za keyboard-interactive
settings-label-ssh-jump_max_depth = Najdublji lanac skakača
settings-label-ssh-remote_keys_max_accounts = Najviše naloga u ključevima servera
settings-label-ssh-remote_keys_backups = Sačuvanih kopija ključeva servera
settings-label-ssh-remote_keys_parallel = Hostova čitanih odjednom u ključevima foldera
settings-label-ssh-keygen_type = Vrsta ključa koju rotacija pravi
settings-label-ssh-key_scope = Koji hostovi dele napravljeni ključ

# secrets
settings-label-secrets-vault-idle_lock_seconds = Zaključaj trezor posle neaktivnih sekundi
settings-label-secrets-vault-remember = Zapamti glavnu lozinku trezora na ovom računaru
settings-label-secrets-backend = Gde idu sačuvane lozinke

# tunnels
settings-label-tunnels-default_bind = Podrazumevana lokalna adresa
settings-label-tunnels-max_parallel = Tunela istovremeno
settings-label-tunnels-auto_start_on_session = Pokreni tunel sa sesijom
settings-label-tunnels-reconnect_backoff_ms = Prvo čekanje pre ponovnog povezivanja
settings-label-tunnels-reconnect_max_backoff_ms = Najduže čekanje pre ponovnog povezivanja
settings-label-tunnels-metrics_window_s = Prozor grafika saobraćaja
settings-label-tunnels-expose_bind_warning = Upozori na adresu van loopback-a
settings-label-tunnels-socks_auth = Prijava klijenata SOCKS5 proksija
settings-label-tunnels-connect_timeout_ms = Vreme čekanja na tunel
settings-label-tunnels-max_connections_per_tunnel = Veza po tunelu
settings-label-tunnels-default_remote_bind = Podrazumevana udaljena adresa

# transfer
settings-label-transfer-profile = Profil prenosa
settings-label-transfer-max_files = Najviše fajlova istovremeno
settings-label-transfer-global_max_files = Najviše fajlova istovremeno preko svih hostova
settings-label-transfer-parallel_files = Fajlova istovremeno
settings-label-transfer-max_chunks_per_file = Delova po fajlu istovremeno
settings-label-transfer-max_channels = SFTP kanala po sesiji
settings-label-transfer-pipeline_depth = Zahteva po kanalu
settings-label-transfer-max_ssh_connections = Dodatne SSH veze
settings-label-transfer-multiconn-server_budget = Dodatne veze po hostu
settings-label-transfer-chunk_size_kb = Veličina dela
settings-label-transfer-small_file_kb = Ispod ove veličine fajl je mali posao
settings-label-transfer-stream_threshold_kb = Iznad ove veličine fajl se strimuje
settings-label-transfer-max_memory_mb = Gornja granica memorije
settings-label-transfer-max_packet_kb = Najveći paket koji se čita
settings-label-transfer-request_kb = Najveći zahtev koji se šalje
settings-label-transfer-priority_levels = Nivoa prioriteta
settings-label-transfer-rate_limit_bps = Ograničenje brzine
settings-label-transfer-rate_limit_scope = Ograničenje brzine po sesiji ili zajedničko
settings-label-transfer-rate_limit_burst_kb = Prasak pre ograničenja
settings-label-transfer-retry-max_attempts = Pokušaja ponovo
settings-label-transfer-retry-base_delay_ms = Prvo čekanje
settings-label-transfer-retry-max_delay_ms = Najduže čekanje
settings-label-transfer-retry-jitter = Slučajnost čekanja
settings-label-transfer-verify = Provera posle prenosa
settings-label-transfer-checksum_algo = Algoritam kontrolnog zbira
settings-label-transfer-atomic_replace = Zameni fajl atomski
settings-label-transfer-atomic_replace_space_threshold_mb = Iznad ove veličine fajl se ne zamenjuje atomski
settings-label-transfer-journal_interval_ms = Interval upisa dnevnika prenosa
settings-label-transfer-journal_path = Fajl dnevnika prenosa
settings-label-transfer-dir_cache_entries = Stavki u kešu foldera
settings-label-transfer-dir_cache_ttl_ms = Trajanje keša foldera
settings-label-transfer-cache_negative_ttl_ms = Koliko se pamti da ime ne postoji
settings-label-transfer-prefetch = Unapred čitaj metapodatke foldera
settings-label-transfer-prefetch_batch = Veličina serije unapred
settings-label-transfer-list_batch_size = Veličina serije pri prikazu foldera
settings-label-transfer-timeout-idle_ms = Vreme mirovanja
settings-label-transfer-timeout-stall_ms = Vreme bez napretka
settings-label-transfer-timeout-connect_ms = Vreme čekanja na vezu
settings-label-transfer-adaptive-min_files = Najmanji broj fajlova za koji kontroler prilagođava
settings-label-transfer-adaptive-step_up = Korak povećanja
settings-label-transfer-adaptive-interval_ms = Interval odluke
settings-label-transfer-adaptive-rtt_window = Uzoraka kružnog kašnjenja u prozoru
settings-label-transfer-auto-rtt_threshold_ms = Kružno kašnjenje iznad koga se koristi više kanala
settings-label-transfer-auto-multiconn_file_mb = Veličina iznad koje se koristi više veza
settings-label-transfer-file_list_limit = Redova po prikazu foldera
settings-label-transfer-show_throughput = Prikaži brzinu prenosa
settings-label-transfer-confirm_before_overwrite = Pitaj pre prepisivanja
settings-label-transfer-max_depth = Najdublji folder koji se obilazi

# sftp
settings-label-sftp-double_click_action = Radnja dvoklika
settings-label-sftp-default_sort = Redosled udaljene liste
settings-label-sftp-sort_key = Taster za sortiranje
settings-label-sftp-view_mode = Prikaz udaljene liste
settings-label-sftp-local_start_dir = Početni lokalni folder
settings-label-sftp-remote_start_dir = Početni udaljeni folder
settings-label-sftp-copy_mode = Šta se dešava kada odredište postoji
settings-label-sftp-preserve_attributes = Sačuvaj atribute fajla
settings-label-sftp-editor = Program koji menja udaljeni fajl
settings-label-sftp-edit_poll_ms = Koliko često se proverava izmenjeni fajl
settings-label-sftp-mode = Kako se dolazi do udaljene strane
settings-label-sftp-transfer_mode = Način prenosa
settings-label-sftp-follow_terminal_cwd = Prati radni folder terminala
settings-label-sftp-diff_text_max_kb = Najveći fajl prikazan u tekstualnom diff-u
settings-label-sftp-copy_key = Taster za kopiranje
settings-label-sftp-move_key = Taster za premeštanje
settings-label-sftp-rename_key = Taster za preimenovanje
settings-label-sftp-new_folder_key = Taster za novi folder
settings-label-sftp-delete_key = Taster za brisanje
settings-label-sftp-refresh_key = Taster za osvežavanje
settings-label-sftp-hidden_key = Taster za skrivene fajlove
settings-label-sftp-select_all_key = Taster za izbor svega
settings-label-sftp-filter_key = Taster za filtriranje
settings-label-sftp-path_key = Taster za polje putanje
settings-label-sftp-parent_key = Taster za nadređeni folder
settings-label-sftp-sync_key = Taster za sinhronizaciju
settings-label-sftp-copy_selection_key = Taster za kopiranje putanja
settings-label-sftp-paste_key = Taster za umetanje putanja

# parallel
settings-label-parallel-default_parallel = Hostova istovremeno
settings-label-parallel-default_timeout_ms = Vreme čekanja komande
settings-label-parallel-kill_on_failure = Zaustavi ostale ako jedan padne
settings-label-parallel-max_hosts = Najviše hostova u jednom pokretanju
settings-label-parallel-confirm_above = Pitaj pre pokretanja na ovoliko hostova
settings-label-parallel-output_limit_bytes = Sačuvanog izlaza po hostu

# macro
settings-label-macro-directory = Folder makroa
settings-label-macro-wait_timeout_ms = Podrazumevano vreme čekanja
settings-label-macro-max_call_depth = Najdublje ugnježđenje makroa
settings-label-macro-record_mouse = Snimaj miš

# keyboard
settings-label-keyboard-broadcast_enter_only = Šalji samo Enter
settings-label-keyboard-chord_timeout_ms = Vreme čekanja akorda
settings-label-keyboard-paste_warning_kb = Granica upozorenja za veliko umetanje

# images
settings-label-images-protocols = Protokoli za slike
settings-label-images-max_width_cols = Najveća širina slike
settings-label-images-max_decode_bytes = Najveća dekodirana slika
settings-label-images-max_concurrent = Slika istovremeno
settings-label-images-max_memory_mb = Gornja granica memorije za slike
settings-label-images-remote_enabled = Dozvoli programu da šalje slike
settings-label-images-placeholder = Tekst umesto odbijene slike
settings-label-images-actions = Šta radi klik na sliku

# ai
settings-label-ai-palette_key = Taster AI palete
settings-label-ai-profile = AI profil
settings-label-ai-permission = Kada agent pita
settings-label-ai-request_timeout_ms = Vreme čekanja na model
settings-label-ai-max_retries = Ponavljanja zahteva
settings-label-ai-retry-base_delay_ms = Prvo čekanje
settings-label-ai-retry-max_delay_ms = Najduže čekanje
settings-label-ai-retry-jitter = Slučajnost čekanja
settings-label-ai-context_lines_default = Redova konteksta uz zahtev
settings-label-ai-context_max_bytes = Najveći poslati kontekst
settings-label-ai-include_scrollback_search = Uključi pretragu istorije u kontekst
settings-label-ai-audit_path = Fajl revizijskog dnevnika
settings-label-ai-budget-max_tokens = Budžet tokena
settings-label-ai-budget-max_calls_per_session = Poziva po sesiji
settings-label-ai-budget-max_cost_per_session_usd = Budžet po sesiji
settings-label-ai-mcp-transport = MCP transport
settings-label-ai-mcp-listen = MCP adresa za slušanje
settings-label-ai-mcp-allow_remote_cleartext = Prihvati običan HTTP izvan petlje
settings-label-ai-mcp-allow_remote = Dozvoli MCP serveru izvan petlje
settings-label-ai-image_max_bytes = Najveća slika poslata modelu

# serial
settings-label-serial-baud = Brzina (baud)
settings-label-serial-parity = Paritet
settings-label-serial-flow_control = Kontrola toka
settings-label-serial-line_mode = Kako se serijska linija baferuje
settings-label-serial-log_format = Da li svaki serijski red dobija vreme
settings-label-serial-reconnect_delay_ms = Čekanje pre ponovnog otvaranja

# update
settings-label-update-url = Adresa servera ažuriranja
settings-label-update-channel = Kanal ažuriranja
settings-label-update-check = Sam proveri ima li ažuriranja
settings-label-update-check_interval_h = Sati između provera
settings-label-update-keep_previous = Sačuvaj prethodnu verziju

# telemetry
settings-label-telemetry-enabled = Telemetrija
settings-label-telemetry-crash_reports = Izveštaji o padu

# cli
settings-label-cli-ssh_default = Šta otvara "emt ssh"
settings-label-cli-ipc_timeout_ms = Vreme čekanja IPC-a
settings-label-cli-ipc_retries = Ponavljanja IPC-a
settings-label-cli-ipc_max_message_bytes = Najveća IPC poruka
settings-label-cli-ipc_path = IPC adresa
settings-label-cli-ipc_dedup_entries = IPC odgovora sačuvanih za ponavljanje
settings-label-cli-io_chunk_bytes = Veličina bloka za čitanje i pisanje u CLI-ju
settings-label-cli-resize_poll_ms = Interval provere veličine terminala
settings-label-cli-pager = Prikaz kroz straničnik
settings-label-cli-pager_threshold_lines = Redova iznad kojih se izlaz straniči
settings-label-cli-exit_codes = Skup izlaznih kodova
settings-label-cli-history_limit = Koliko istorije komandi se čita
settings-label-cli-open_spawns = "emt open" pokreće prozor

# log
settings-label-log-level = Nivo dnevnika
settings-label-log-max_size_mb = Veličina dnevnika pre rotacije
settings-label-log-redact_secrets = Sakrij tajne u dnevniku
settings-label-log-max_binary_mb = Najveći CLI binarni fajl
settings-label-ai-audit = Evidentiraj AI radnje
settings-label-ai-enabled = Uključi AI
settings-label-ai-mcp-allow_hosts = Hostovi do kojih MCP server sme da stigne
settings-label-ai-mcp-quiet_ms = MCP vreme tišine izlaza (ms)
settings-label-ai-mcp-run_timeout_ms = MCP vreme čekanja sesije (ms)
settings-label-ai-mcp-badge_linger_ms = MCP zadržavanje oznake (ms)
settings-label-ai-mcp-deny = Komande koje MCP server odbija
settings-label-ai-mcp-rules-deny = Komande koje asistent nikad ne sme da pokrene
settings-label-ai-mcp-rules-destructive = Komande koje uvek pitaju
settings-label-ai-mcp-rules-safe = Komande koje se pokreću bez pitanja
settings-label-ai-mcp-host_permission = Nivo dozvole po hostu ili fascikli
settings-label-ai-mcp-grants = Dozvoljeno bez ponovnog pitanja
settings-label-ai-mcp-enabled = Uključi MCP server
settings-label-ai-redact = Sakrij tajne pre slanja
settings-label-cli-completions = Dopunjavanje u ljusci
settings-label-cli-ssh_compat = Kompatibilnost sa OpenSSH-om
settings-label-images-enabled = Prikaži slike u terminalu
settings-label-log-file = Fajl dnevnika
settings-label-log-max_files = Broj fajlova dnevnika koje se čuvaju
settings-label-log-profile_events = Beleži događaje profilisanja
settings-label-parallel-collect_stdout = Prikupi izlaz paralelnih komandi
settings-label-serial-auto_reconnect = Ponovo otvori posle prekida
settings-label-serial-data_bits = Bitovi podataka
settings-label-serial-echo = Lokalni eho
settings-label-serial-log_enabled = Beleži serijsku sesiju
settings-label-serial-log_path = Putanja dnevnika serijske sesije
settings-label-serial-ports = Serijski portovi
settings-label-serial-scan_usb = Traži USB serijske uređaje
settings-label-serial-stop_bits = Stop bitovi
settings-label-sftp-download_dir = Fascikla za preuzimanje
settings-label-sftp-follow_symlinks = Prati simboličke veze
settings-label-sftp-hidden_files = Prikaži skrivene fajlove
settings-label-sftp-invert_key = Taster za obrtanje izbora
settings-label-sftp-show_owner = Prikaži kolonu vlasnika
settings-label-ssh-auto_reconnect = Automatski se ponovo poveži
settings-label-ssh-compression = Kompresija
settings-label-ssh-control_master = Deli SSH veze
settings-label-ssh-sftp_subsystem = Koristi SFTP podsistem
settings-label-ssh-store_known_hosts = Čuvaj poznate hostove
settings-label-terminal-bracketed_paste = Umetanje u zagradama
settings-label-terminal-cursor_blink = Treptanje kursora
settings-label-terminal-default_shell = Podrazumevana ljuska
settings-label-terminal-drop_action = Spuštanje fajla na terminal
settings-value-terminal-drop_action-path = Upiši putanju u komandnu liniju
settings-value-terminal-drop_action-upload = Otpremi u udaljeni radni folder
settings-label-terminal-dim_bold = Priguši podebljan tekst
settings-label-terminal-font_ligatures = Ligature fonta
settings-label-terminal-reflow = Preraspodela teksta pri resize-u
settings-label-terminal-selection_color = Boja izbora
settings-label-terminal-sync_output_timeout_ms = Vreme zadržavanja sinhronizovanog izlaza
settings-label-terminal-url_detection = Prepoznaj veze
settings-label-transfer-adaptive-enabled = Prilagodljivi prenosi
settings-label-transfer-cache_strict = Stroga keš memorija prenosa
settings-label-tunnels-reconnect = Ponovo poveži tunele
settings-label-ui-animations = Animacije
settings-label-ui-chrome_bg = Pozadina prozora
settings-label-ui-confirm_quit = Potvrdi pre izlaska
settings-label-ui-menu_bar_bg = Pozadina trake menija
settings-label-ui-sidebar_bg = Pozadina bočne trake
settings-label-ui-status_bar = Prikaži statusnu traku
settings-label-ui-status_bar_bg = Pozadina statusne trake
settings-label-ui-tab_bar_bg = Pozadina trake kartica
settings-label-ui-tab_inactive_bg = Pozadina neaktivne kartice
settings-label-ui-text_muted = Boja prigušenog teksta
settings-label-ui-text_primary = Boja osnovnog teksta
settings-label-ui-toolbar_bg = Pozadina trake sa alatkama

# Trake statusa. Nota je **ključ**: rečenica koju prozor danas ispisuje je
# engleski red ispod, reč po reč, a srpski red je ista rečenica na drugom
# jeziku. Nota sa vrednošću u sebi je red sa mestom — `{ $name }` — i poziv ga
# popunjava.
clipboard.copied-characters-one = kopirano { $count } znak
clipboard.copied-characters-few = kopirano { $count } znaka
clipboard.copied-characters-many = kopirano { $count } znakova
clipboard.copied-characters-colours-one = kopirano { $count } znak sa bojama
clipboard.copied-characters-colours-few = kopirano { $count } znaka sa bojama
clipboard.copied-characters-colours-many = kopirano { $count } znakova sa bojama
clipboard.copied-html-source = kopiran je HTML izvor ({ $count } znakova)
clipboard.copy-over-html = HTML
clipboard.copy-over-text = običan tekst
clipboard.display-server = { $why } (da li radi grafički server?)
clipboard.empty = clipboard ne drži tekst
clipboard.failed = clipboard je odbio: { $why }
clipboard.handle-in-use = držač clipboardsa je zauzet
clipboard.html-not-built = formatirana (HTML) kopija nije mogla da se napravi
clipboard.no-thread = nema niti za clipboard: { $why }
clipboard.poisoned = clipboard je ostao u lošem stanju
clipboard.read-in-flight = drugo čitanje clipboardsa je još u toku
clipboard.reader-stopped = čitač clipboardsa je stao bez odgovora
clipboard.refused = kopiranje je odbijeno: { $why }
clipboard.selection-invalid = izbor više nije ispravan: njegovi redovi su preuređeni ili skraćeni
clipboard.timeout = clipboard nije odgovorio za { $ms } ms; program koji ga drži je možda zauzet
clipboard.unavailable = nema clipboardsa ovde: { $why }
copy-limit.size-line = Izbor ima najmanje { $size }; granica je { $limit }. Kopirati svejedno?
copy-limit.title = Kopiranje velikog izbora
file-picker.could-not-run = { $program } nije mogao da se pokrene: { $why }
file-picker.exit-code = Birač je završio sa kodom izlaza { $code }.
file-picker.failed = Birač fajlova nije uspeo: { $why }.
file-picker.missing = Na ovom računaru nema birača fajlova.
file-picker.named-no-file = Birač nije naveo nijedan fajl.
file-picker.named-no-file-there = Birač nije naveo nijedan fajl koji postoji.
file-picker.no-exit-code = { $program } je završio bez koda izlaza
file-picker.said = { $why } — poruka: { $said }
file-picker.thread-ended = Nit birača je završila bez odgovora.
file-picker.unusable = Birač fajlova je odgovorio nečim neupotrebljivim: { $why }.
key-batch-dialog.busy = { $name } još radi; jedan host u jednom trenutku — ključ fascikle pravi prvi pokret koji mu treba
key-batch-dialog.done = { $name } je gotov
key-batch-dialog.failed = { $name } nije uspeo u koraku { $step }
key-batch-dialog.operation-install = instalacija
key-batch-dialog.operation-rotate = rotacija
key-batch-dialog.running = { $name } — operacija: { $operation }
keygen-dialog.bad-kind = "{ $kind }" nije vrsta ključa koju ova izrada ima: to je jedna od { $kinds }
keygen-dialog.empty-file-name = Fajl je prazan: ključ treba ime.
keygen-dialog.fingerprint = { $fingerprint } upisan u { $path }
keygen-dialog.generating = Pravi se ključ vrste { $kind }: ovo će potrajati.
keygen-dialog.passphrase-mismatch = Dve lozinke se ne poklapaju — ključ nije upisan.
osc52.ask = Server je zatražio da postavi clipboard ({ $bytes } bajtova) — potvrdite ili otkažite.
osc52.clipboard-set-from-server = Clipboard je postavljen sa servera ({ $bytes } bajtova)
osc52.no-selection = Server je zatražio izbor clipboardsa koji ovaj terminal nema.
osc52.not-base64 = Zahtev servera za clipboard nije bio base64 i zanemaren je.
osc52.refuse-read = Server je zatražio tekst iz clipboardsa i odbijen je.
osc52.server-given-clipboard = Serveru je dat tekst iz clipboardsa.
osc52.too-large = Zahtev servera za clipboard je odbijen: { $bytes } bajtova je preko granice od { $limit }.
search.count = { $n } od { $m } za { $needle }
search.idle = unesi šta da se traži; Enter traži, Esc zatvara
search.no-match-all = nema poklapanja za { $needle } u celom istorijatu. { $sentence }; { $action }
search.no-match = nema rezultata za { $needle } u poslednjih { $cap } redova. { $sentence }; { $action }
status.ai-clipboard-refused = AI: clipboard ju je odbio: { $e }
status.ai-command-on-clipboard = AI: komanda je na clipboardu
status.ai-edit-command = AI: uredi komandu, pa izaberi Pokreni ovde ili Odbaci
status.ai-no-command = AI: nema komande za kucanje
status.ai-no-session = AI: nema sesije u koju bi se kucalo
status.ai-rejected = AI: odbačeno — ništa nije pokrenuto
status.ai-session-refused = AI: sesija ju je odbila: { $e }
status.ai-typed = AI: u sesiju je ukucano { $bytes } bajtova — pritisni Enter da se pokrene
status.ai-unknown-answer = AI: nepoznat odgovor "{ $other }" — ništa nije pokrenuto
status.alias-no-bookmark = { $alias } nema oznaku, pa novi ključ nema gde da se zabeleži; uvezi ga prvo (Sesije -> Uvoz iz SSH konfiguracije…)
status.bad-file-name = { $name } nije ime fajla: { $reason }
status.bad-font-size = zatražena je veličina slova od { $pt } pt, što nije veličina
status.binding-refused-many = veze { $keys } su odbijene; podrazumevane iz šeme su na snazi
status.chord-pending = { $key } — čeka se drugi taster
status.binding-refused-one = veza "{ $one }" je odbijena; podrazumevana iz šeme je na snazi
status.bookmark-alias-saved = "{ $alias }" je sačuvan
status.bookmark-copied = "{ $alias }" je kopiran kao "{ $name }"
status.bookmark-empty-name = ime ne može biti prazno: ništa nije upisano
status.bookmark-saved = "{ $name }" je sačuvan
status.bookmark-saved-with-note = oznaka "{ $name }" je sačuvana; { $note }
status.bookmark-values-from-config = vrednosti oznake "{ $alias }" dolaze iz SSH konfiguracije; čuvanje ih ovde kopira ih u oznaku
status.bookmarks-not-readable = oznake se ne mogu pročitati: prozor nije dobio podatak gde je fajl sa oznakama
status.bookmarks-not-writable = oznake se ne mogu upisati: prozor nije dobio podatak gde je fajl sa oznakama
status.bookmarks-read-failed = oznake se ne mogu pročitati: { $e }
status.broadcast-label-few = EMITOVANJE: { $tabs } taba
status.broadcast-label-many = EMITOVANJE: { $tabs } tabova
status.broadcast-label-one = EMITOVANJE: { $tabs } tab
status.broadcast-no-tab = Emitovanje: nijedna kartica nije izabrana — desni klik na karticu je izabire
status.broadcast-off = Emitovanje je isključeno: pritisci idu samo u ovaj panel
status.broadcast-on = { $label } · Esc ili Ctrl+Shift+B ga zaustavlja
status.broadcast-tab-off = emitovanje: ova kartica više ne prima tastere
status.broadcast-tab-on = emitovanje: ova kartica sada prima tastere
status.cancel-nothing-yet = { $note } (ništa još nije otkazano)
status.checked-hosts-few = označeno { $n } hosta u { $group }
status.checked-hosts-many = označeno { $n } hostova u { $group }
status.checked-hosts-one = označeno { $n } host u { $group }
status.clipboard-clear-failed = clipboard nije mogao da se očisti: { $e }
status.clipboard-no-path = clipboard ne drži putanju
status.clipboard-read-failed = clipboard nije mogao da se pročita: { $error }
status.clipboard-set-failed = clipboard nije mogao da se postavi: { $e }
status.clipboard-unavailable-why = clipboard nije dostupan: { $why }
status.clipboard-write-failed = clipboard nije mogao da se upiše: { $e }
status.close-panel-first = prvo zatvori panel
status.command-restored = komanda je vraćena ({ $count } bajtova, bez završne linije) — pritisni Enter da se pokrene
status.connecting-to = povezivanje sa { $name } …
status.copied-password-cleared = kopirana lozinka je očišćena iz clipboardsa
status.copy-cancelled = kopiranje je otkazano
status.copy-failed = kopiranje: { $e }
status.copy-key-failed = kopiraj prečicu: { $why }
status.copy-key-no-row = kopiraj prečicu: nijedan red nije izabran
status.copy-no-session = kopiranje: nema sesije iz koje bi se kopiralo
status.copy-nothing-selected = kopiranje: ništa nije izabrano
status.copy-over-limit = { $name } je preko granice od { $limit } bajtova — potvrdi ili otkaži
status.copy-selection-gone = kopiranje: izbor je nestalo — ništa nije kopirano
status.copy-selection-invalid = kopiranje: izbor više nije ispravan
status.copy-selection-invalid-nothing = kopiranje: izbor više nije ispravan — ništa nije kopirano
status.copy-unknown-answer = kopiranje je dobilo nepoznat odgovor "{ $other }"
status.cpu-no-inline-images = ovaj prozor crta CPU, a on ne može da crta slike u tekstu
status.demo-selection = demo: izbor u režimu { $mode } preko četiri reda
status.editing-syntax = uređuje se definicija sintakse u "{ $slot }"
status.exported-to = izvezeno { $count } u { $path }
status.file-exported = izvezeno u { $file }
status.file-imported = uvezeno { $file }
status.file-parse-failed = { $file } se ne može parsirati: { $why }
status.file-read-failed = { $file } se ne može pročitati: { $e }
status.filter-cleared = filter je očišćen
status.filter-no-match = nijedan host ne odgovara { $text }
status.filter-open = pretraga: kucaj ime ili adresu, Enter povezuje, Esc briše
status.filter-rows = { $shown } od { $total } redova
status.first-run-step-saved = korak pri prvom pokretanju je sačuvan
status.first-run-step-not-saved = korak je uklonjen za ovu sesiju, ali stanje nije sačuvano
status.first-run-hidden = vodič pri prvom pokretanju je sakriven
status.first-run-hide-not-saved = vodič je sakriven za ovu sesiju, ali stanje nije sačuvano
status.folder-checklist-cannot-run = lista fascikli ne može da se pokrene: ovaj prozor nema SSH konfiguraciju ili ne može da pita za ključ hosta
status.folder-checklist-unavailable = lista fascikli nije dostupna: prozor nije dobio podatak gde je SSH konfiguracija
status.folder-holds-hosts-few = fascikla "{ $path }" drži { $hosts } hosta; premesti ih ili obriši ih prvo
status.folder-holds-hosts-many = fascikla "{ $path }" drži { $hosts } hostova; premesti ih ili obriši ih prvo
status.folder-holds-hosts-one = fascikla "{ $path }" drži { $hosts } host; premesti ih ili obriši ih prvo
status.folder-key-unavailable = ključ fascikle nije dostupan: prozor nije dobio podatak gde je SSH konfiguracija
status.folder-read-failed = fascikla { $path } se nije mogla pročitati: { $e }
status.folder-read-failed-why = fascikla { $path } se nije mogla pročitati: { $why }
status.history-offset = istorija −{ $n }
status.mcp-level = MCP nivo { $level }: asistent radi bez pitanja
status.mcp-listening = MCP: { $addr }
status.mcp-call = MCP: { $tool } na { $session }
status.home-cannot-close = kartica Početna ne može da se zatvori
status.home-no-menu = kartica Početna nema svoj meni
status.home-no-pane = kartica Početna nema panel za podelu
status.host-added = host "{ $name }" je dodat
status.host-deleted = "{ $what }" je obrisan
status.host-in-no-folder = izabrani host nije ni u jednoj fascikli
status.host-manager-unavailable = upravljač hostova nije dostupan: prozor nije dobio podatak gde je SSH konfiguracija
status.host-panel-unavailable = panel hostova nije dostupan: prozor nije dobio podatak gde je SSH konfiguracija
status.host-renamed = "{ $what }" je sada ime
status.split-with-local = podela ssh okna sada otvara lokalnu ljusku
status.split-no-bookmarks = nema oznaka ni ssh hostova za podelu
split-bookmark.title = Podela na oznaku
split-bookmark.choose-first = Prvo izaberite oznaku.
status.split-with-same-host = podela ssh okna sada otvara isti host
status.folder-created = Fascikla "{ $name }" je napravljena
status.folder-renamed = Fascikla je preimenovana u "{ $name }"
status.host-moved = "{ $name }" je premešten u "{ $folder }"
status.host-moved-top = "{ $name }" je premešten na vrh stabla
tree-drag.moved-beside = "{ $name }" premešteno pored "{ $other }"
tree-drag.folder-moved = Fascikla "{ $name }" premeštena u "{ $folder }"
tree-drag.folder-moved-top = Fascikla "{ $name }" premeštena na vrh stabla
tree-drag.refused-into-itself = Fascikla se ne može premestiti u samu sebe ni u svoje podfascikle: "{ $name }"
tree-drag.refused-taken = Tamo već postoji fascikla "{ $name }"
tree-drag.not-movable = Mogu se premeštati samo sačuvane sesije i njihove fascikle; ova potiče iz SSH konfiguracije
tree-drag.refused-sorted = Bočna traka je sortirana, pa se stavke ne mogu ručno postavljati. Desnim klikom na prazan deo bočne trake izaberite Redosled: ručni. Premeštanje u fasciklu i dalje radi.
tree-move.moved = "{ $name }" premešteno
tree-sort.changed = Redosled bočne trake: { $order }
tree-sort.manual = ručni
tree-sort.name = po imenu A–Z
tree-sort.name-desc = po imenu Z–A
tree-sort.host = po hostu
host-tooltip.name = Ime
host-tooltip.alias = Alijas
host-tooltip.hostname = Adresa hosta
host-tooltip.port = Port
host-tooltip.user = Korisnik
host-tooltip.auth = Prijava
host-tooltip.auth-password = Lozinka
host-tooltip.auth-key = Ključ: { $path }
host-tooltip.note = Beleška
status.image-dropped = slika je stigla pre nego što je prozor postojao i odbačena je
status.import-checklist-unavailable = lista uvoza nije dostupna: prozor nije dobio podatak gde je SSH konfiguracija
status.import-failed = uvoz nije uspeo: { $e }
status.imported-hosts-few = uvezeno { $n } hosta u bočnu traku
status.imported-hosts-many = uvezeno { $n } hostova u bočnu traku
status.imported-hosts-one = uvezeno { $n } host u bočnu traku
status.item-nothing-selected = { $label }: ništa nije izabrano
status.jumped-next-prompt = prešlo se na sledeći komandni znak
status.jumped-previous-prompt = prešlo se na prethodni komandni znak
status.jumped-to-command = prešlo se na komandu
status.key-copied = kopirano { $key }
status.keyboard-side-tabs = tastatura: bočne kartice
status.keyboard-status = tastatura: statusna traka
status.keyboard-tabs = tastatura: kartice
status.keyboard-terminal = tastatura: terminal
status.keyboard-tree = tastatura: stablo
status.keyboard-macros-panel = tastatura: panel makroa
status.keyboard-tunnels-panel = tastatura: panel tunnela
status.label-not-open = { $label } nije otvoren
status.label-nothing-selected = { $label }: ništa nije izabrano
status.latency = { $ms } ms
status.latency-under-1ms = <1 ms
status.layout-not-written = fajl rasporeda nije mogao da se upiše: { $why }
status.legacy = ⚠ zastarelo
status.legacy-name = u upotrebi je zastareli algoritam: { $algorithm }
status.local-shell-failed = lokalni shell nije pokrenut: { $e }
status.macro-needs-name = makro treba ime
status.macro-mouse-outside = makro je stao: pokret mišem pada van okna
status.macro-name-taken = već postoji makro sa imenom { $name }
status.macro-not-loaded = makro nije mogao da se pročita: { $e }
status.macro-play-no-macro = ne postoji makro po imenu { $name }
status.macro-play-no-tab = ne postoji kartica sa identifikatorom { $id }
status.macro-not-played = makro nije izvršen: { $e }
status.macro-not-removed = makro nije uklonjen: { $e }
status.macro-not-saved = makro nije sačuvan: { $e }
status.macro-over = makro je završen
status.macro-renamed = makro se sada zove { $name }
status.macro-saved = makro { $name } je sačuvan
status.macro-duplicated = kopirano u makro { $name }
status.macro-exported = makro { $name } je izvezen u { $path }
status.macro-not-exported = makro nije izvezen: { $e }
status.macro-step-bad-text = ovaj tekst ne može da se pošalje: { $reason }
status.macro-step-bad-ms = pauza nije ceo broj milisekundi: { $value }
status.macro-session-gone = makro je zaustavljen: sesija u kojoj se izvršio više ne postoji
status.macro-stopped = makro je zaustavljen: { $reason }
status.macro-stopped-bytes = makro je zaustavljen: panel nije preuzeo bajtove
status.macros-no-directory = makroi nemaju fasciklu: prozor ne zna gde žive
status.macros-not-listed = makroi se ne mogu nabrojati: { $e }
status.mapping-applied = preslikavanje je primenjeno
status.mapping-not-applied = preslikavanje nije primenjeno: { $e }
status.marked-prompt = ovaj red je označen kao komandni znak
status.menu-closed = meni je zatvoren
status.menu-closed-nothing-highlighted = meni je zatvoren: ništa nije bilo označeno
status.menu-no-point = meni nema tačku za izbor
status.menu-not-over-session = meni nije otvoren nad sesijom
status.multi-exec-off = režim višestrukog izvršavanja je isključen — izbor i kartice se zadržavaju
status.multi-exec-on = režim višestrukog izvršavanja: { $count } kartica, svaki taster ide u sve njih
status.named-with-reason = { $name } — razlog: { $reason }
status.connect-failed-short = { $name }: povezivanje nije uspelo ({ $reason })
status.reason-host-key-changed = ključ hosta je promenjen, odbijeno
status.reason-host-key = ključ hosta odbijen
status.no-action-for-button = { $name }: za ovo dugme nije definisana radnja
status.no-command-to-jump = nema komande na koju se može preći
status.no-command-to-restore = nema komande koja bi se vratila
status.no-earlier-prompt = nema ranijeg komandnog znaka
status.no-first-run-step = nema koraka pri prvom pokretanju { $index }
status.no-folder-selected = nijedna fascikla nije izabrana
status.no-syntax-directory = Ovaj prozor nema fasciklu za definicije sintakse
status.no-home-directory = kućna fascikla nije poznata, pa nema rc fajla za uređivanje
status.no-host-checked = nijedan host nije označen
status.no-host-selected = nijedan host nije izabran
status.no-later-prompt = nema kasnijeg komandnog znaka
status.no-macro-to-edit = nema makra za izmenu: prvo izaberi jedan
status.no-macro-to-play = nema makra za izvršavanje: prvo izaberi jedan
status.no-macro-to-remove = nema makra za uklanjanje: prvo izaberi jedan
status.no-menus = traka menija nema menije
status.no-pane-to-highlight = nema panela čije bi se isticanje promenilo
status.no-pane-to-split = nema panela koji bi se ovde podelio
status.no-panel-here = ova kartica nema svoj panel u koji bi se ušlo
status.no-prompt-to-mark = alternativni ekran nema komandni znak za označavanje
status.no-recording = nema snimanja da se zaustavi
status.no-row-selected = nijedan red nije izabran
status.no-scrollback = nema istorije za brisanje
status.no-session = nema sesije
status.no-session-for-macro = nema sesije u koju bi makro mogao da se izvrši
status.no-session-to-jump = nema sesije u koju bi se skočilo
status.no-session-to-mark = nema sesije u kojoj bi se označio komandni znak
status.no-session-to-restore = nema sesije u koju bi se komanda vratila
status.no-such-bookmark = nema oznake sa imenom "{ $alias }"
status.no-such-command = nema te komande
status.no-such-menu = { $label }: nema tog menija
status.no-such-tab = nema te kartice
status.note-joined = { $note } · i { $added }
status.note-with-reason = { $note } — razlog: { $why }
status.nothing-chosen = ništa nije izabrano
status.nothing-pasted = ništa nije moglo da se zalepi
status.nothing-selected = ništa nije izabrano
status.nothing-selected-pick-row = ništa nije izabrano — prvo izaberi red
status.nothing-to-retry = nema ničega da se ponovi
status.nothing-to-run = nema ničega da se pokrene
status.onboarding = koraci pri prvom pokretanju su na kartici Home: uvezi svoje hostove, izaberi veličinu slova i vidi gde su podešavanja
status.pane-not-cuttable = ovaj panel se ne može ovde podeliti
status.pane-too-small = ovaj panel je premali da se podeli na četiri: { $cols }x{ $rows } ćelija, a najmanje je { $min_cols }x{ $min_rows }
status.panel-closed = panel je zatvoren
status.host-picker-no-hosts = nema hostova za izbor
status.panel-nothing-else = u ovom panelu nema ničeg drugog ka čemu bi se prešlo
status.parallel-run-unavailable = paralelno pokretanje nije dostupno: ovom prozoru nije rečeno kako da dopre do hostova
status.keygen-started = ključ se pravi: za RSA ključ to traje trenutak
status.keygen-cancelled = pravljenje ključa je otkazano: ništa nije upisano
status.keygen-already-running = ključ se već pravi: sačekaj ga ili ga otkaži
status.parallel-run-cancelled = pokretanje je otkazano: svaki host je zaustavljen
status.password-forgotten = sačuvana lozinka je zaboravljena
status.password-hidden = lozinka je ponovo sakrivena
status.password-saved = lozinka je sačuvana
status.password-stored = lozinka za { $target } je sačuvana u { $store }
status.password-not-stored-host-key = lozinka za { $target } nije sačuvana: ključ ovog hosta je potvrđen u ovoj sesiji, pa host još nije poznat — čuva se samo za ovu sesiju
status.password-not-stored-policy = lozinka za { $target } nije sačuvana: ovaj profil nikada ne čuva lozinke — čuva se samo za ovu sesiju
status.password-store-failed = lozinka za { $target } nije sačuvana — { $store } je odbio upis: { $reason } — čuva se samo za ovu sesiju, i sledeće povezivanje ponovo pita
status.vault-still-locked = sef je i dalje zaključan
status.vault-unlocked = sef je otključan
status.paste-analyser = { $note } — analizator je našao { $count } i nije pitao
status.paste-cancelled = lepljenje: otkazano
status.paste-clipboard-empty = lepljenje: clipboard ne drži tekst
status.paste-failed = lepljenje: { $e }
status.paste-no-session = lepljenje: nema sesije u koju bi se zalepilo
status.paste-session-refused = lepljenje: sesija ju je odbila: { $e }
status.paste-unknown-answer = lepljenje: nepoznat odgovor "{ $other }" — ništa nije poslato
status.pasted-bytes = zalepjeno { $count } bajtova
status.path-copied = kopirano { $path }
status.path-copy-failed = putanja nije mogla da se kopira: { $error }
status.path-empty = putanja ne može biti prazna
status.path-restored = putanja je vraćena na { $path }
status.paths-copied-one = kopirana { $count } putanja
status.paths-copied-few = kopirane { $count } putanje
status.paths-copied-many = kopirano { $count } putanja
status.paths-copied-with-reason-one = kopirana { $count } putanja — { $reason }
status.paths-copied-with-reason-few = kopirane { $count } putanje — { $reason }
status.paths-copied-with-reason-many = kopirano { $count } putanja — { $reason }
status.paths-copy-failed = putanje nisu mogle da se kopiraju: { $error }
status.playing = izvršava se { $name }
status.preset-paths-missing = predzaceti nisu dostupni: prozoru nije rečeno gde je fajl sa oznakama
status.preset-saved = predzacet "{ $name }" je sačuvan
status.queued-transfers-one = u redu je { $count } prenos — { $reason }
status.queued-transfers-few = u redu je { $count } prenosa — { $reason }
status.queued-transfers-many = u redu je { $count } prenosa — { $reason }
status.queued-transfers-only-one = u redu je { $count } prenos
status.queued-transfers-only-few = u redu je { $count } prenosa
status.queued-transfers-only-many = u redu je { $count } prenosa
status.queued-uploads-one = u redu je { $count } otpremanje
status.queued-uploads-few = u redu je { $count } otpremanja
status.queued-uploads-many = u redu je { $count } otpremanja
status.recorded = snimljeno { $name }
status.recording = snimanje { $name }
status.recording-already-running = snimanje već teče: zaustavi ga pre pokretanja novog
status.play-while-recording = prvo zaustavi snimanje: makro se ne može reprodukovati dok se snima
status.recording-not-saved = makroi nemaju fasciklu: snimanje nije sačuvano
status.rotation-no-host-key = rotacija nije dostupna: ovaj prozor ne može da pita za ključ hosta
status.rotation-unavailable = rotacija nije dostupna: prozor nije dobio podatak gde je SSH konfiguracija
status.row-not-built = { $label } nije dostupno
status.saved-not-shown = sačuvano u fajl, ali ovde nije prikazano: { $key } — { $why }
status.scrollback-cleared = obrisano { $n } redova istorije
status.search-closed = pretraga je zatvorena
status.search-no-session = ova kartica nema sesiju za pretragu
status.select-all-no-session = izaberi sve: nema sesije
status.select-all-nothing = izaberi sve: nema ničega za izbor
status.selected-everything = izabrano je sve
status.selected-line = izabran je red
status.selected-rows-one = izabrano { $count } red
status.selected-rows-few = izabrano { $count } reda
status.selected-rows-many = izabrano { $count } redova
status.selected-to-line-end = izabrano do kraja reda
status.selected-to-line-start = izabrano do početka reda
status.selected-word = izabrana je reč
status.server-clipboard-cancelled = Zahtev servera za clipboard je otkazan
status.server-clipboard-no-session = server je zatražio clipboard i nema sesije koja bi odgovorila
status.server-clipboard-not-text = zahtev servera za clipboard nije bio tekst i zanemaren je
status.server-clipboard-read-failed = server je zatražio clipboard i nije mogao da se pročita: { $e }
status.server-clipboard-unknown = zahtev servera za clipboard je dobio nepoznat odgovor "{ $other }"
status.session-ended = Sesija je završena: { $reason }
status.session-refused-command = sesija je odbila komandu: { $e }
status.settings-not-saved = podešavanja nisu sačuvana: nema fajla podešavanja
status.settings-not-saved-key = podešavanja nisu sačuvana: { $key } — { $e }
status.settings-not-saved-tried = { $note } (pokušano { $path })
status.sftp-keyboard-back = SFTP pregledač je vratio tastaturu
status.sftp-open-failed = SFTP pregledač nije mogao da se otvori: { $error }
status.sftp-pick-local-file = izaberi fajl u lokalnom panelu, pa ponovo izaberi Otpremi na kartici SFTP
status.sidebar-collapsed = bočna traka je sklopljena — klikni na njenu karticu ili pritisni Ctrl+Shift+S da je vratiš
status.single-mode-already-one = režim jednog terminala: ova kartica već ima jedan panel
status.single-mode-no-panes = režim jednog terminala: kartica Početna nema panele
status.single-mode-one-pane = režim jednog terminala: jedan panel u ovoj kartici
status.slot-not-user-definition = "{ $slot }" nije jedna od osam korisničkih definicija: { $names }
status.slot-saved = sačuvano { $slot } i primenjeno u ovom panelu
status.slot-saved-not-usable = sačuvano { $slot }, ali ne može da se koristi: { $why }
status.slots-filled = ispunjeno je { $filled } praznih mesta primerima
status.snippet-copied = isječak je kopiran u clipboard
status.startup-macro-failed = { $name }: pokretni makro nije pokrenut: { $e }
status.startup-macro-no-credentials = { $name }: pokretni makro nije pokrenut: skladište kredencijala nije dostupno
status.startup-macro-mouse-outside = pokretni makro je stao: pokret mišem pada van okna
status.startup-macro-stopped = pokretni makro je zaustavljen: { $reason }
status.startup-macro-stopped-bytes = pokretni makro je zaustavljen: panel nije preuzeo bajtove
status.syntax-editor-closed = uređivač sintakse je zatvoren
status.syntax-highlighting-already = isticanje sintakse: { $name } je već ovde korišćeno
status.syntax-highlighting-set = isticanje sintakse: { $name } u ovom panelu
status.syntax-loaded = definicija u "{ $after }" je učitana
status.syntax-not-usable = "{ $name }" ne može da se koristi: { $why }
status.submenu-closed = podmeni je zatvoren
status.submenu-closed-empty = podmeni je zatvoren: ništa nije bilo označeno
status.technical-names-hidden = tehnička imena: sakrivena
status.technical-names-shown = tehnička imena: prikazana
status.thread-not-started = { $name }: nit nije mogla da se pokrene ({ $e })
status.title-bar-failed = naslovna traka nije mogla da se promeni: { $detail }
status.tile-view-label = mreža kartica: { $label }
status.tile-view-off = mreža kartica je isključena
status.tile-view-on = mreža kartica: { $label } — Ctrl+Shift+B šalje u izabrane ploče
status.top-of-tree = ovo je vrh stabla
status.transfers-waiting-one = { $count } prenos čeka — ova sesija nema udaljenu stranu koja bi ga prebacila
status.transfers-waiting-few = { $count } prenosa čeka — ova sesija nema udaljenu stranu koja bi ih prebacila
status.transfers-waiting-many = { $count } prenosa čeka — ova sesija nema udaljenu stranu koja bi ih prebacila
status.transfers-waiting-no-remote-one = { $count } prenos čeka — ova sesija nema udaljenu stranu
status.transfers-waiting-no-remote-few = { $count } prenosa čeka — ova sesija nema udaljenu stranu
status.transfers-waiting-no-remote-many = { $count } prenosa čeka — ova sesija nema udaljenu stranu
status.tunnels = tuneli: { $n }
status.tunnels-name = pokrenutih tunela: { $n }; klik otvara panel Tuneli
status.window-size-unknown = nije se mogla odrediti veličina prozora
split.axis-horizontal = jedno iznad drugog
split.axis-vertical = jedno pored drugog
split.refused-columns = podela ({ $axis }) treba { $needed } kolona sa svake strane, a ovaj panel ima { $got }; uvećaj prozor ili promeni { $key }
split.refused-rows = podela ({ $axis }) treba { $needed } redova sa svake strane, a ovaj panel ima { $got }; uvećaj prozor ili promeni { $key }

# --- Panelove rečenice ---

# The **empty states** of the window's lists: the sentence a list draws when
# it has nothing in it, the action a person can take, and the error and
# loading rows. The key is the row's identity; the sentence a person reads
# is the catalogue's.
empty-states.session-tree = Još nema hostova — bočna traka navodi hostove koje ste izabrali
empty-states.tools-tab = Još nema tunela — panel navodi tunele ovog prozora
empty-states.macros-tab = Još nema makroa — panel navodi makroe koje ste snimili
empty-states.sftp-tab = Nema udaljene strane — ova sesija je lokalna
empty-states.sftp-not-connected = Ova sesija nije povezana — prvo je povežite, pa ponovo otvorite karticu Fajlovi
empty-states.sftp-connecting = Ova sesija se još povezuje — fajlovi se pojavljuju kad se poveže
empty-states.remote-listing = Ovaj folder je prazan — server ovde nije naveo nijedan fajl
empty-states.host-manager = Nema hosta za prikaz — menadžer navodi hostove iz vašeg ssh config fajla i vaših bookmark-ova
empty-states.keybindings = Nijedna akcija se ne može prevezati — panel navodi sve akcije ovog prozora
empty-states.search-results = Pretraga nije našla ništa u redovima koje je pročitala
empty-states.files-local = Ova fascikla nema fajlova — lokalni panel navodi fasciklu u kojoj je kartica otvorena
empty-states.files-queue = Još nema prenosa — kolona navodi fajlove koje kopirate između panela
empty-states.action.import-from-ssh-config = Uvoz iz SSH konfiguracije…
empty-states.action.new-session = Nova sesija…
empty-states.action.add-a-tunnel = Dodaj tunel…
empty-states.action.record-a-macro = Snimi makro…
empty-states.action.refresh-the-listing = Osvežite listu
empty-states.action.import-from-another-program = Uvoz iz drugog programa…
empty-states.action.new-session-in-this-folder = Nova sesija u ovoj fascikli…
empty-states.action.run-bookmark-preset = Pokrenite "emt bookmark preset" da napravite jedan
empty-states.action.run-diagnostics = Pokrenite "emt diagnostics" da je ponovo proverite
empty-states.action.run-keybinds-list = Pokrenite "emt keybinds list" da vidite tabelu
empty-states.action.esc-clears-the-search = Esc briše pretragu; kraća reč nalazi više.
empty-states.action.install-the-shell-integration = Instalirajte shell integraciju sa "emt shell-integration install"
empty-states.action.change-the-local-start-dir = Promenite "sftp.local_start_dir" sa "emt config", pa ponovo otvorite karticu Fajla
empty-states.action.select-a-file = Izaberite fajl i pritisnite taster kopiranja
empty-states.error.bookmarks = Fajl sa bookmark-ovima se ne može pročitati: { $path }
empty-states.error.source = Izvorni fajl se ne može pročitati: { $path }
empty-states.error.ssh-config = SSH konfiguracija se ne može pročitati: { $path }
empty-states.error.remote-listing = Udaljena lista fajlova u { $path } se ne može pročitati
empty-states.error.local-folder = Lokalna fascikla se ne može pročitati: { $path }
empty-states.error-action.fix-or-diagnose = Popravite datoteku, ili pokrenite "emt diagnostics" da vidite šta nije u redu
empty-states.error-action.check-the-path = Proverite putanju, pa ponovo pokrenite "emt import"
empty-states.error-action.fix-or-validate = Popravite datoteku, ili pokrenite "emt validate"
empty-states.error-action.fix-the-folder = Popravite fasciklu ili promenite "sftp.local_start_dir", pa ponovo otvorite karticu Fajla
empty-states.loading.reading = Čitanje { $path }…
empty-states.loading.reading-ssh-config = Čitanje SSH konfiguracije u { $path }…
empty-states.loading.listing = Navedene stavke u { $path }…

# The **host manager**'s own words.
host-manager.imported = uvezeno
hosts.column-name = Ime
hosts.column-address = Adresa
hosts.column-imported = Uvezen
hosts.column-source = Izvor

# The **serial port**'s own words.
serial-transport.nothing-yet = serial port još nema šta da kaže
serial-transport.disconnected = serial port je prekinut
serial-transport.busy = serijski uređaj ne prihvata izlaz

# The **tile view**'s own words.
tile-view.layout.single = jedna ploča
tile-view.layout.two-columns = 2 kolone
tile-view.layout.two-rows = 2 reda
tile-view.bar = Mreža kartica — { $label } · strana { $page }/{ $pages }
tile-view.multi-exec = Režim višestrukog izvršavanja: komande se šalju u sve terminale

# The **tunnel panel**'s own words.
tunnel-panel.port-taken = Port { $port } na { $bind } je već zauzet.

# The **update panel**'s own words.
update-panel.no-record = Ovaj prozor nema gde da zapamti proveru ažuriranja
update-panel.bad-version = Verzija ove verzije programa nije verzija: { $why }.

# The **syntax highlighting**'s own words.
syntax.unknown-definition = "{ $name }" nije definicija koju ova verzija programa ima (ugrađene su { $names }, a korisničkih je osam: custom-1…custom-8)
syntax.definition-cannot-be-used = terminal.syntax = "{ $name }" ne može da se koristi: { $why }; "{ $default }" se koristi umesto njega

# The **new session** form's own words: the refusals it answers with when a
# value is not one it can use.
connect-dialog.host-empty = Host je prazan: unesite ime hosta ili alias sa kojim se povezujete.
connect-dialog.not-a-port = "{ $raw }" nije port: port je broj između 1 i 65535
connect-dialog.port-zero = Port 0 nije port: port je između 1 i 65535.
connect-dialog.not-an-auth-mode = "{ $raw }" nije način autentikacije: to je jedno od { $modes }
connect-dialog.bookmark-exists = Bookmark sa imenom "{ $name }" već postoji; nije prepisan.
connect-dialog.no-such-bookmark = Nema bookmark-a sa imenom "{ $alias }"; ništa nije upisano.

# The **new host** form's own words: the refusals it answers with when a
# value is not one it can use.
preset-dialog.needs-a-name = Bookmark treba da ima ime.
preset-dialog.needs-a-host = Bookmark treba da ima host za povezivanje.
preset-dialog.not-a-port = "{ $port }" nije port
preset-dialog.no-such-preset = Nema preseta sa imenom "{ $preset }".

# The **paste panel**'s own words: what it says about the size of the paste
# it is about to send.
paste-dialog.size-label = Veličina
paste-dialog.size-value = { $bytes } bajtova
paste-dialog.size-value-kb = { $bytes } bajtova ({ $kb } KB)
paste-dialog.size = Umetak sadrži { $bytes } bajtova.
paste-dialog.size-kb = Umetak sadrži { $bytes } bajtova ({ $kb } KB).

# The **folder checklist**'s own words: the word a row carries — colour is
# never the only signal — the key a row has, and the operation a *Run* does.
key-batch-dialog.state.not-done = nije urađeno
key-batch-dialog.state.running = u toku
key-batch-dialog.state.done = urađeno
key-batch-dialog.state.failed = neuspelo
key-batch-dialog.no-key = nema ključa

# The **keybindings panel**'s own words: what it says when a binding cannot
# be written.
keybindings-dialog.no-settings-file = podešavanja nisu sačuvana: nema fajla podešavanja
keybindings-dialog.not-saved = podešavanja nisu sačuvana: { $key } — { $why }
keybindings-dialog.saved-not-shown = sačuvano u fajl, ali ovde nije prikazano: { $key } — { $why }

# The **key rotation panel**'s own words: what each step's row says while
# the rotation runs.
rotate-dialog.waiting = čeka
rotate-dialog.skipped = Preskočeno: { $reason }.
rotate-dialog.step-failed = Neuspelo: { $detail }.
rotate-dialog.no-such-bookmark = Nema bookmark-a sa imenom "{ $alias }"

# The **host details panel**'s own words: what it says about the password it
# keeps, and where a value came from.
host-details-dialog.empty-password = Lozinka ne može biti prazna.
host-details-dialog.no-saved-password = nema sačuvane lozinke
host-details-dialog.no-saved-password-to-copy = Nema sačuvane lozinke koja bi se kopirala.
host-details-dialog.no-saved-password-to-forget = Nema sačuvane lozinke koja bi se zaboravila.
host-details-dialog.password-locked = Lozinka je u zaključanom sefu.
host-details-dialog.password-not-read = Lozinka nije mogla da se pročita: { $why }.
host-details-dialog.password-not-saved = Lozinka nije mogla da se sačuva: { $why }.
host-details-dialog.password-not-forgotten = Lozinka nije mogla da se zaboravi: { $why }.
host-details-dialog.passwords-differ = Dve lozinke nisu iste.
host-details-dialog.nothing-to-copy = Nema ničega da se kopira: polje za lozinku je prazno.
host-details-dialog.clipboard-refused = Mehanizam za kopiranje je odbio: { $why }.
host-details-dialog.source.default = podrazumevano
host-details-dialog.source.runtime = u radu
host-details-dialog.source.bookmark = ← bookmarks.toml

# The **folder key panel**'s choice sentence and explanatory disclosure.
folder-key-dialog.details-label = Kako se ključ ove fascikle koristi
folder-key-dialog.type-the-path = Prvo unesite putanju postojećeg privatnog ključa.
folder-key-dialog.file-does-not-exist = { $file } ne postoji; ključ fascikle mora da bude postojeći fajl privatnog ključa
folder-key-dialog.now-get = Hostovi fascikle sada dobijaju { $file }.
folder-key-dialog.now-share = Hostovi fascikle sada dele ključ generisan za nju.
folder-key-dialog.was-cleared = Izbor fascikle je obrisan.
folder-key-dialog.not-saved = Izbor nije mogao da se sačuva: { $why }.

# The **clipboard panel**'s own words: what the server asked for, in the
# words a person reads.
osc52.size = Program u sesiji želi da stavi { $bytes } bajtova na vaš clipboard.
osc52.size-kb = Program u sesiji želi da stavi { $bytes } bajtova ({ $kb } KB) na vaš clipboard.
osc52.payload-not-read = Sadržaj se nije mogao pročitati.
osc52.payload-not-text = Sadržaj nije bio tekst.

# The **session sheet**'s own words: the marker a secret field shows instead
# of its value.
session-sheet.redacted = «skriveno»
session-sheet.password-confirm = Potvrda lozinke

# The **software renderer**'s own words: what the status strip says when the
# window is drawn by the CPU, and what the renderer says when it cannot
# start.
software.cpu-setting-reason = renderer je postavljen na "cpu" ("ui.renderer")
# **Obaveštenje** koje podizanje na CPU diže: kratka činjenica, jer se
# obaveštenje crta u uglu i duga rečenica izlazi iz prozora. **Puna**
# rečenica — sa razlogom vozača — je na stranici Dijagnostike
# (`software.surface-refused`).
software.cpu-fallback-notice = prozor crta CPU
software.renderer-sentence = softversko prikazivanje — nema GPU adaptera: { $detail }
software.surface-refused = GPU površina nije mogla da se podesi, pa prozor crta CPU. ({ $reason })
software.surface-refused-bare = površina je odbila podešavanje
software.gpu-drawn = GPU iscrtava ovaj prozor
software.gpu-refusal = GPU putanja nije mogla da se pokrene ({ $reason })
software.no-adapter = na ovom računaru nema GPU adaptera
software.window-title = Emuterra (softversko)

# The **link handler**'s own words: what it says when a URL is refused and
# when the operating system's program cannot be started.
urls.too-long = URL ima { $length } znakova; granica je { $limit }
urls.not-a-scheme = "{ $scheme }" nije šema koju ovaj program otvara (http, https, ftp, file)
urls.not-a-url = ovo nije URL sa http, https, ftp ili file šemom
urls.text-mismatch = tekst kaže { $visible }, a veza pokazuje na { $target }; nije otvorena
urls.link-too-long = veza ima { $length } znakova; granica je { $limit }
urls.not-own-host = "{ $host }" nije host ove sesije, pa veza nije otvorena
urls.launcher-refused = veza ka fajlu "{ $name }" pokrenula bi program na ovom računaru, pa nije otvorena
urls.no-url-opener = nema instaliranog programa za otvaranje URL-ova
urls.no-file-opener = nema instaliranog programa za otvaranje fajlova
urls.file-from-remote-session = veza ka fajlu iz udaljene sesije imenuje putanju na ovom računaru, pa nije otvorena
urls.xdg-open-not-started = "xdg-open" nije mogao da se pokrene: { $why }
urls.open-not-started = "open" nije mogao da se pokrene: { $why }
urls.windows-refused-the-file = Windows je odbio fajl (ShellExecuteW je vratio { $code })
urls.windows-refused-the-url = Windows je odbio URL (ShellExecuteW je vratio { $code })

# The **file picker**'s own words: what it says when the operating system's
# own dialog could not be opened or answered nothing.
file-picker.com-not-started = COM nije mogao da se pokrene na ovoj niti: { $code }
file-picker.not-opened = Birač fajlova nije mogao da se otvori: { $why }.
file-picker.not-set-up = Birač fajlova nije mogao da se podesi: { $why }.
file-picker.named-no-file-with-why = Birač fajlova nije naveo nijedan fajl: { $why }.
file-picker.named-no-file-plain = Birač fajlova nije naveo nijedan fajl.
file-picker.folder-not-opened = Fascikla { $folder } nije mogla da se otvori: { $why }.
file-picker.folder-not-usable = Fascikla { $folder } nije mogla da se upotrebi: { $why }.

# The **session tree's** own sentences: the names the tree asks for, the
# questions it asks and the reasons it refuses. The key is the row's
# identity; the sentence a person reads is the catalogue's.
tree-menu.name-empty-message = Naziv ne može biti prazan.
tree-menu.folder-name-ends-with-separator = "{ $name }" se završava separatorom; fascikla se zove "{ $plain }"
tree-menu.host-name-with-separator = "{ $name }" ne može biti naziv hosta: "/" razdvaja putanju fascikle
tree-menu.duplicate-name = { $name } kopija
tree-menu.duplicate-name-numbered = { $name } kopija { $n }
tree-menu.new-folder = Nova fascikla
tree-menu.new-subfolder = Nova potfascikla
tree-menu.folder = Fascikla
tree-menu.subfolder = Potfascikla
tree-menu.rename-folder = Preimenuj fasciklu
tree-menu.rename-host = Preimenuj host
tree-menu.rename-tab-title = Preimenovanje kartice — { $name }
tree-menu.rename-tab-help = Ostavite prazno da biste ponovo koristili naziv sesije.
tree-menu.rename-action = Preimenuj
tree-menu.move-to-folder = Premesti u fasciklu
tree-menu.top-of-tree = (bez fascikle - vrh stabla)
tree-menu.existing-folders = Postojeće fascikle
tree-menu.name = Naziv
tree-menu.delete-folder = Obrisati fasciklu "{ $path }"?
tree-menu.delete-host = Obrisati host "{ $alias }"?
tree-menu.delete = Obriši
tree-menu.delete-empty-message = Biće obrisana.
tree-menu.delete-folder-one = Obrisaće se i { $hosts } host u njoj.
tree-menu.delete-folder-few = Obrisaće se i { $hosts } hosta u njoj.
tree-menu.delete-folder-many = Obrisaće se i { $hosts } hostova u njoj.
tree-menu.delete-host-message = Bookmark i njegova podešavanja biće obrisani.

# The **import checklist**'s own sentences: what the panel says when the
# file it was given cannot be read, and what the CSV's preview shows. The
# key is the row's identity; the sentence a person reads is the catalogue's.
import-dialog.role-name = Naziv
import-dialog.role-host = Host
import-dialog.role-port = Port
import-dialog.role-user = Korisnik
import-dialog.role-group = Grupa
import-dialog.not-a-csv = Ova lista nije CSV fajl.
import-dialog.column-not-in-file-one = Kolona { $n } nije u fajlu — fajl ima { $count } kolonu.
import-dialog.column-not-in-file-few = Kolona { $n } nije u fajlu — fajl ima { $count } kolone.
import-dialog.column-not-in-file-many = Kolona { $n } nije u fajlu — fajl ima { $count } kolona.
import-dialog.no-column-named = Fajl nema kolonu sa imenom "{ $value }".
import-dialog.mapping-has-no-host = Preslikavanje ne kaže koja kolona drži hosta.
import-dialog.not-a-program = "{ $program }" nije program iz kojeg se uvozi — programi su: { $programs }
import-dialog.emuterra-export-from-the-shell = Emuterra izvoz se uvozi iz šela: emt import --from emuterra <path>.
import-dialog.csv-needs-a-path = Uvoz CSV-a treba putanju fajla.
import-dialog.preview = Pregled: { $alias } → { $user }@{ $host }:{ $port }.
import-dialog.preview-no-host = Pregled: preslikavanje ne daje hosta.
import-dialog.preview-failed = Pregled: { $why }.

# The **font resolver**'s own sentences: the note a fallback carries when a
# family is not installed, cannot be read or is not monospaced. The key is the
# note's identity; the sentence a person reads is the catalogue's.
fonts.not-installed = { $key }: font "{ $family }" nije instaliran; koristi se "{ $fallback }"
fonts.not-readable = { $key }: font "{ $family }" nije mogao da se pročita ({ $why }); koristi se "{ $fallback }"
fonts.not-monospaced = { $key }: font "{ $family }" nije monospačan; koristi se "{ $fallback }"

# **Nadogradnjeni katalozi**: fajl koji je osoba napisala pored
# `settings.toml` i u kojem je red koji čitač nije mogao da iskoristi.
# Rečenica imenuje fajl i red, jer to je ono što osoba mora da ispravi.
i18n.override-problem = nadogradnjeni katalog { $file } ima problem na redu { $line }: { $problem }

# **Editor sintakse**: nazivi osam slotova — engleski nazivi terminala su
# provereni kapijom — i odbijanja kojima panel odgovara.
syntax-editor.slot-underline = Podvlakivanje
syntax-editor.slot-red = Crvena
syntax-editor.slot-green = Zelena
syntax-editor.slot-yellow = Žuta
syntax-editor.slot-blue = Plava
syntax-editor.slot-magenta = Magenta
syntax-editor.slot-cyan = Cijan
syntax-editor.slot-blinking = Treptenje
syntax-editor.no-name = Definicija nema ime: ime je ono što meni prikazuje.
syntax-editor.matchers-unknown = Poklapanja nisu lista koju ova verzija programa poznaje: { $e }.
syntax-editor.cannot-create = { $path } ne može da se napravi: { $e }
syntax-editor.cannot-write = { $path } ne može da se upiše: { $e }

# **Kolona prenosa**: rečenice reda, brojevi u zbirnoj liniji, pitanje koje
# red postavlja i beleške koje statusna traka nosi u ime kolone. Ključ je
# identitet rečenice; rečenicu koju čovek čita daje katalog.
transfer-queue.ascii-cost = ASCII: krajevi linija se ovde pretvaraju, pa su veličine različite i prenos se ne može nastaviti na delu
transfer-queue.ascii-mark = ASCII
transfer-queue.speed-pending = brzina se računa
transfer-queue.eta-seconds = preostalo { $seconds } s
transfer-queue.eta-minutes = preostalo { $minutes } min
transfer-queue.eta-hours = preostalo { $hours } h
transfer-queue.state.waiting = čeka
transfer-queue.state.transferring = prenosi se
transfer-queue.state.verifying = provera
transfer-queue.state.paused = pauzirano
transfer-queue.state.done = završeno
transfer-queue.state.failed = neuspelo
transfer-queue.state.cancelled = otkazano
transfer-queue.count-active = aktivno: { $count }
transfer-queue.count-waiting = čeka: { $count }
transfer-queue.count-done = završeno: { $count }
transfer-queue.count-failed = neuspelo: { $count }
transfer-queue.count-paused = pauzirano: { $count }
transfer-queue.count-cancelled = otkazano: { $count }
transfer-queue.conflict-question = { $name } — već postoji
transfer-queue.apply-all = Primeni na sve
transfer-queue.folder-of-files = { $name } — fascikla sa { $files } fajlova
transfer-queue.folder = { $name } — fascikla
transfer-queue.cancel-all-armed = otkaži sve: pritisnite ponovo da otkažete svaki prenos
transfer-queue.no-transfer-chosen = prvo izaberite prenos
transfer-queue.already-finished = { $name }: već je završeno, nema šta da se otkaže
transfer-queue.paused-note = { $name }: pauzirano
transfer-queue.started-again = { $name }: pokrenuto ponovo
transfer-queue.cancelled-note = { $name }: otkazano
transfer-queue.cancelled-many = otkazano { $count } prenosa
transfer-queue.resume-paused = { $name } — pauzirano
transfer-queue.resume-running = { $name } — ranije je radilo
transfer-queue.resume-waiting = { $name } — ranije je čekalo
transfer-queue.no-queue = Nema prenosa.
status.search-on = pretraga: { $what } uključena za ovaj prozor ("{ $key }" je podrazumevana vrednost)
status.search-off = pretraga: { $what } isključena za ovaj prozor ("{ $key }" je podrazumevana vrednost)
status.setting-said-with-why = { $said } — razlog: { $why }
status.no-session-bridge = { $name }: ova verzija programa ne može da otvara sesije
status.layout-set-aside = fajl rasporeda je odložen u stranu: { $path }
status.layout-not-readable = fajl rasporeda se ne može pročitati: { $why }

# The **window's own** sentences: the notes the status strip carries, the
# refusals the panels answer with, and the answers the window gives over the
# IPC. The key is the sentence's identity; the sentence a person reads is
# the catalogue's.
status.field-selected = izabrano { $count } znakova
status.field-hidden = polje je sakriveno: njegov tekst nije kopiran
status.field-nothing-selected = ništa nije izabrano
status.field-copied = kopirano { $count } znakova
status.field-copy-failed = u međuspremnik nije moglo da se upiše: { $e }
status.field-cut-failed = tekst nije izrezan: u međuspremnik nije moglo da se upiše ({ $e }); tekst i izbor su ostali isti
status.field-read-failed = međuspremnik nije mogao da se pročita: { $e }
status.connect-panic = unutrašnja greška pri povezivanju na { $name }: { $words }
status.connect-panic-bare = unutrašnja greška pri povezivanju na { $name }
status.session-panic = panika: { $words }
status.session-panic-bare = panika
status.zoom-note = { $pt } pt ({ $reset } resetuje)
status.ui-zoom-note = interfejs { $scale }× ({ $reset } resetuje)
status.tunnel-runtime-refused = izvršno okruženje tunela nije moglo da se napravi
status.clipboard-not-installed = međuspremnik nije instaliran
status.search-regex-label = regularni izraz
status.search-case-label = razlikovanje velikih i malih slova
status.rename-unchanged = { $name } (ništa se nije promenilo)
status.bookmark-store-missing = oznaka ne može da se sačuva: prozor nije dobio putanju do fajla sa oznakama
status.sheet-not-open = list nije otvoren
status.settings-store-missing = prozor nije dobio putanju do fajla podešavanja
status.bookmarks-store-missing = prozor nije dobio putanju do fajla sa oznakama
status.bookmark-missing-after-write = fajl sa oznakama je odgovorio da nema oznake sa imenom "{ $name }"
status.password-not-committed = lozinka nije sačuvana: panel hosta nije otvoren
status.preset-needs-name = šablon mora da ima ime
status.export-plaintext-warning = lozinke bi bile zapisane kao običan tekst — potvrdite pre izvoza
status.export-not-a-format = to nije format za izvoz
status.export-needs-a-file = izvoz treba fajl u koji piše
status.export-not-available = izvoz nije dostupan: prozor nije dobio putanju do ssh konfiguracije
status.sessions-not-read = sesije nije moglo da se pročitaju
status.export-passphrase-short = lozinka za izvoz mora da ima bar { $shortest } znakova
status.local-pane-not-open = lokalno krilo nije otvoreno: jednom otvorite Sessions → Files…
status.path-has-no-name = putanja { $path } nema ime koje bi moglo da bude fajl
status.local-pane-nothing-selected = u lokalnom krilu ništa nije izabrano — otvorite Sessions → Files… i izaberite fajl
status.macro-recording-paused = snimanje: pauzirano na upitu za lozinku
status.macro-recording = snimanje { $name }
status.rec-cell = ● SNIMA { $name }
status.recording-name = Snima se makro { $name } — kliknite da zaustavite
status.macro-playing = reprodukcija { $name }
status.url-opened = otvoreno { $url }
status.no-host-named = nijedan host nije imenovan
status.no-tab-with-id = nijedna kartica nema identifikator { $id }
status.not-a-tab-or-pane = { $name } nije identifikator kartice ni krila
status.no-tab-or-pane-id = nijedna kartica ni krilo nema identifikator { $wanted }
status.lines-must-be-more = broj redova mora da bude veći od nule, a bio je { $lines }
status.search-no-query = pretraga nema upit
status.unknown-key-name = „{ $key }" nije taster: upiši ime kao što je enter, up, f10 ili ctrl+c
status.transfer-unknown-op = nepoznata operacija prenosa "{ $op }" (koristite ls, put, get, pause, resume ili cancel)
status.transfer-needs-id = operacija prenosa "{ $op }" traži identifikator prenosa
status.no-transfer-with-id = nijedan prenos nema identifikator { $id }
status.transfer-needs-paths = "{ $op }" traži bar jedan izvor i odredišni folder
status.transfer-no-remote = ova sesija nema udaljenu stranu, pa se ništa ne može preneti
status.transfer-bad-path = ne može se preneti "{ $path }": { $why }
status.tunnel-unknown-op = nepoznata operacija tunela "{ $op }" (koristite ls, start ili stop)
status.tunnel-needs-target = operacija tunela "{ $op }" traži identifikator ili ime tunela
status.no-tunnel-named = nijedan tunel nema identifikator ili ime "{ $name }"
status.tunnel-expose-needs-person = ovaj tunel sluša van loopback adrese, pa ga samo osoba može pokrenuti iz panela Tuneli
status.remote-file-list-not-asked = lista fajlova udaljene sesije pripada radniku te sesije, a ovaj prozor ga nije mogao pokrenuti
status.remote-file-list-no-side = ova sesija nema udaljenu stranu, pa se njen folder ne može izlistati
status.directory-not-readable = folder "{ $path }" ne može da se pročita: { $e }
status.directory-changed = folder "{ $path }" se promenio dok se čitao: { $e }
status.unknown-layout = { $other } nije raspored koji ova verzija poznaje; to je v, h ili quad
status.session-not-a-tab-or-pane = "{ $session }" nije identifikator kartice ni krila
export-dialog.the-file-you-name = Fajl koji navedete.
export-dialog.plaintext-warning = Lozinke bi bile zapisane kao običan tekst — ko može da pročita { $file }, može da pročita i njih.
settings-page.bundled-terminal-face = ugrađeni JetBrains Mono
settings-page.bundled-ui-face = ugrađeni Inter
settings-page.schema-empty-value = ništa
pane.local = Lokalno
pane.local-numbered = Lokalno { $n }
pane.disconnected = Nije povezano
status.font-at-limit = font je već na svojoj granici od { $limit } pt
status.font-size-is = veličina fonta je već { $current } pt
status.interface-at-limit = interfejs je već na svojoj granici od { $limit }×
status.interface-is = interfejs je već { $reached }×

# Rečenice koje prozor crta: svaka je ključ, a engleski red je rečenica
# koju prozor prikazuje.
#
# **Množina** broja je pravilo kataloga (`plural.rule`), kao svuda drugde:
# engleski kaže *line* i *lines*, srpski kaže *red*, *reda* i *redova*.

# Pet dugmeta SFTP trake: **kratka** reč na dugmetu i **puno** ime koje čita
# ekran i savet prikazuju.
sftp-tool.up = Gore
sftp-tool.refresh = Osveži
sftp-tool.get = Preuzmi
sftp-tool.put = Otpremi…
sftp-tool.put-folder = Otpremi fasciklu…
sftp-tool.download = Preuzmi
sftp-tool.upload = Otpremi…
sftp-tool.upload-folder = Otpremi fasciklu…
sftp-tool.new-folder = Nova fascikla
sftp-tool.new = Nova fasc.
sftp-tool.more = Više…

# Koren stabla — grupa pod kojom stoje sve sesije.
tree-menu.user-sessions = Korisničke sesije

# Pilula koja kaže koliko je izlaza stiglo neviđeno.
status.new-lines-one = ↓ 1 novi red
status.new-lines-few = ↓ { $count } nova reda
status.new-lines-many = ↓ { $count } novih redova

# Odgovor trake za pretragu kad nije našla ništa.
search.count-no-match = nema rezultata

# Napomena koja kaže koje redove lista pokazuje.
status.rows-of = redova { $first }–{ $last } od { $total }

# Savet na ivici trake sa strane.
status.sidebar-edge-tooltip = prevuci da promeniš veličinu · dvoklik da sakriješ

# Ponuda trake da se napuni hostovima koje je ranije pokazivala.
status.ssh-config-reloaded-hosts-one = SSH konfiguracija je ponovo učitana: { $count } host
status.ssh-config-reloaded-hosts-few = SSH konfiguracija je ponovo učitana: { $count } hosta
status.ssh-config-reloaded-hosts-many = SSH konfiguracija je ponovo učitana: { $count } hostova
status.ssh-config-reloaded-problems-one = i { $count } problem
status.ssh-config-reloaded-problems-few = i { $count } problema
status.ssh-config-reloaded-problems-many = i { $count } problema
status.ssh-config-reload-unavailable = ovaj prozor ne može ponovo da pročita SSH konfiguraciju
status.keyring-unavailable = nijedan sistemski ključenik (Secret Service) ne radi; koristi se trezor u { $path }
sidebar.bookmarks-root = Obeleživači
sidebar.import-offer-one = Uvezi { $hosts } host koji je traka ranije pokazivala? (Sesije → Uvoz iz SSH konfiguracije…)
sidebar.import-offer-few = Uvezi { $hosts } hosta koje je traka ranije pokazivala? (Sesije → Uvoz iz SSH konfiguracije…)
sidebar.import-offer-many = Uvezi { $hosts } hostova koje je traka ranije pokazivala? (Sesije → Uvoz iz SSH konfiguracije…)

# Dve rečenice SFTP krila.
sftp-pane.listing-cut = lista je presečena na { $count } stavki — folder ima još
sftp-pane.worker-gone = SFTP radnik je otišao
sftp-pane.scp-badge = SCP
sftp-pane.sudo-badge = sudo
sftp-pane.one-item-only = Preimenovanje, Svojstva i Dozvole rade nad jednom stavkom. Izaberite jedan red.
status.scp-needs-sftp = Ovo traži SFTP; sesija koristi SCP (sftp.mode)
status.scp-in-use = Fajlovima se pristupa preko SCP-a (sftp.mode)
status.sudo-opening = Otvara se SFTP kanal preko sudo
status.sudo-next-transfer = sudo važi za sledeći prenos: red je još u toku
status.sudo-off-next-transfer = Vaš nalog važi za sledeći prenos: red je još u toku
status.sudo-on = Pregled ide preko sudo
status.sudo-off = Pregled je opet pod vašim nalogom
status.sudo-failed = sudo je isključen: { $reason }
status.sudo-off-failed = Povratak na običan SFTP kanal nije uspeo: { $reason }
sudo-dialog.title = Lozinka za sudo na { $host }
sudo-dialog.account = sudo radi za { $user }
sudo-dialog.remember = Zapamti sudo lozinku
sudo-dialog.answer = Koristi sudo
status.scp-fell-back = Server je odbio SFTP podsistem, pa se fajlovima pristupa preko SCP-a
transfer-queue.scp-paused = Pauzirano: SCP ne može da nastavi, pa ovaj fajl kreće ponovo od početka
transfer-queue.scp-no-resume = SCP ne može da nastavi prenos: fajl se šalje ponovo od početka
transfer-queue.scp-verify = SCP proverava samo veličinu: ostali nivoi provere traže SFTP

# Odbijanje povezivanja kad pitanje sefa nije odgovoreno.
connect.vault-not-unlocked = sef nije otključan: pitanje nije odgovoreno

# Tri odbijanja slika.
image-menu.images-off = slike su isključene (images.enabled = false)
image-menu.remote-images-off = ovaj host možda ne šalje slike (images.remote_enabled = false)
image-menu.bad-base64 = base64 slike se nije mogao dekodirati: { $error }

# Tri odbijanja AI provajdera.
ai-panel.ai-off = AI je isključen u podešavanjima (ai.enabled = false)
ai-panel.no-api-key = nema API ključa za profil '{ $profile }' — sačuvajte jedan sa "emt ai key set"
ai-panel.unknown-provider = provajder '{ $provider }' nije jedan koji ova verzija poznaje — provajderi su anthropic i openai

# Napomene koje pokretanje prozora stavlja na statusnu traku.
shell-integration.write-failed = Skripte za shell integraciju nisu mogle da se upišu u { $dir }: { $error }.
status.config-problem = u konfiguraciji je problem: { $detail }
status.config-problem-more = i još { $count }; "emt validate" ih navodi sve
status.unknown-icon = ikona "{ $name }" grane "{ $alias }" nije jedna koju ova verzija ima; koristi se podrazumevana ikona
status.no-bookmarks-yet = još nema oznaka; traka pokazuje hostove koje ste izabrali — uvezi jedan sa Sesije → Uvoz iz SSH konfiguracije…, a lokalna ljuska je u međuvremenu otvorena
status.no-hosts-yet = nema hostova u { $path }; lokalna ljuska je otvorena i stablo će se samo popuniti kad ih bude

# Napomena koju nosi zamena lokalne ljuske.
status.default-shell-not-a-program = terminal.default_shell imenuje "{ $shell }", a to nije program koji ovaj računar ima; koristi se platformina ljuska
status.details = Detalji
status.renderer = Crtač: { $name }
status.details-name = detalji statusa; klik otvara celu poruku
status.details-title = Poruke statusa
status.details-empty = Još nema poruka.
status.details-copied = Poruke statusa su kopirane.
status.details-copy-failed = Poruke statusa nisu mogle da se kopiraju: { $e }
status.details-count-one = { $count } poruka
status.details-count-few = { $count } poruke
status.details-count-many = { $count } poruka

# Dva prikaza koje Files krilo još ne crta.
files.list-view-not-drawn = Prikaz liste nije dostupan. Koristite prikaz sa detaljima.
files.large-icons-view-not-drawn = Prikaz velikih ikona nije dostupan. Koristite prikaz sa detaljima.

# Rečenice **saveta** sedam bedža. Slika činjenice je slika koju čovek mora
# da dekodira, a savet je mesto gde se dekodiranje dešava.
badge.saved-password = za ovog hosta je u keychain-u sačuvana lozinka
badge.password-only = ovaj host se autentikuje samo lozinkom
badge.legacy = ovom hostu su potrebni stari algoritmi
badge.tunnels = ovaj host ima definicije tunela
badge.proxy-jump = do ovog hosta se dolazi preko ProxyJump-a
badge.sftp-notes = ovaj host ima beleške ili oznake
badge.insecure-host-key = ovaj host ne proverava ključeve hosta (StrictHostKeyChecking no, iz SSH konfiguracije ili obeleživača); promenite to pod „Provera ključa hosta“ u prozoru Izmeni sesiju
badge.config-problem = blok ovog hosta u ssh konfiguraciji ima greške
diagnostics-page.row-host = { $message } (host: { $hosts })

# Rečenice **grešaka** SFTP krila. Vrsta greške je njen identitet; reči su
# kataloga.
sftp-pane.timeout-connect = server nije odgovorio na SFTP rukovanje
sftp-pane.timeout = server je prestao da odgovara
sftp-pane.refused = server je odbio listu: { $detail }

# Server je odgovorio pregledaču fajlova **tekstom** umesto SFTP-om
# (ForceCommand, skripta za prijavu koja nešto ispiše). Jedan red i za
# prozor i za komandnu liniju: rečenica navodi uzrok i pokazuje šta je došlo.
sftp-fault.not-sftp = Server je odgovorio pregledaču fajlova tekstom umesto SFTP-a — obično je to ForceCommand ili skripta za prijavu koja nešto ispiše. Server je poslao: “{ $sample }”.

# Broj onoga što je traka za pretragu našla: rečenica koju traka crta kad
# pretraga nešto nađe.
search.count-of = { $n } od { $m }
# **Obuhvat** pretrage, pokazan u traci kada je granica konačna: pretraga koja
# nije našla ništa ne sme da zvuči kao da istorijat nema taj red.
search.scope-newest = Najnovijih { $rows } redova

# Šta traka kaže kursoru kada stane na jedno od njenih triju dugmadi: dugme i
# **taster** koji zastupa, da miš bude način da se tasteri nauče, a ne da ih se
# izbegne. Tasteri su polja za pretragu: `Enter` je starije poklapanje,
# `Shift+Enter` novije, a `Esc` zatvara.
search.tip-prev = Prethodno poklapanje — Shift+Enter
search.tip-next = Sledeće poklapanje — Enter
search.tip-close = Zatvori pretragu — Esc

# Rečenice **About** stranice. Vrednosti su prozora — putanja, familija
# fonta, broj — a reči oko njih su kataloga.
help.notices-found = { $path } ({ $crates } paketa, { $assets } resursa)
help.font-at-size = { $family }, { $size } pt
help.family-bundled = { $family } (ugrađen)

# The **overlay's** own sentence.
instrument.not-measured = { $label } — nije izmereno

# Opisi redova stranice Podešavanja, po jedan za svaki ključ šeme: sivi tekst
# ispod naziva reda. Id = `settings-doc-` + ključ sa crticama umesto tačaka
# (isti nastavak kao `settings-label-`). Engleski tekst je `Spec.doc` iz šeme
# reč po reč; ovo je njegov prevod.

# general
settings-doc-general-confirm_close_with_sessions = Pita pre nego što se prozor zatvori dok je neka veza još otvorena, da slučajan klik ne prekine rad.
settings-doc-general-restore_layout_on_start = Pri pokretanju ponovo otvara kartice i okna koje je prozor imao kad je zatvoren.
settings-doc-general-start_tab = Kartica na kojoj se prozor otvara.
settings-doc-general-single_instance = Šta radi druga instanca programa.
settings-doc-general-restore_connect = Da li se vraćeno okno hosta samo povezuje ili čeka da se to zatraži.
settings-doc-general-lock_wait_ms = Koliko "config set" čeka drugog pisca pre nego što odustane; 0 = odmah.
settings-doc-general-lock_stale_ms = Preuzmi zaključavanje starije od ovoga (napušteno posle pada procesa).

# bookmarks
settings-doc-bookmarks-backup_count = Koliko se rotiranih verzija fajla sa obeleživačima čuva.

# export
settings-doc-export-default_format = Format na kojem se otvara dijalog Izvoz sesija.
settings-doc-export-mremoteng_kdf_iterations = Broj PBKDF2 iteracija kojima mRemoteNG izvoz šifruje lozinke i koje navodi u fajlu.
settings-doc-export-min_passphrase_len = Najkraća lozinka (fraza) koju prihvata izvoz u sopstvenom formatu (.emtexport).

# ui
settings-doc-ui-theme = Tema boja prozora; vrednosti dolaze iz tabele tema samog prozora.
settings-doc-ui-language = Jezik programa: „auto“ prati jezik operativnog sistema, ostale vrednosti su jezici koji dolaze uz program.
settings-doc-ui-show_help = Da li se pomoćni tekst prikazuje u iskačućim panelima po podrazumevanim podešavanjima.
settings-doc-ui-dark_title_bar = Naslovna traka prozora na Windowsu: „auto“ prati tamnoću teme, „on“ i „off“ to nadjačavaju; druge platforme nemaju naslovnu traku koju program crta.
settings-doc-ui-screen_reader = Da li prozor objavljuje stablo pristupačnosti: „auto“ i „on“ omogućavaju čitaču ekrana da čita prozor, „off“ ne objavljuje ništa.
settings-doc-ui-ui_scale = Razmera celog interfejsa: tip slova i ikone i raspored — visine traka, red i uvlačenje stabla, širina bočne trake; 1.0 je isporučena veličina, a faktor skaliranja ekrana je množi kada se prati.
settings-doc-ui-follow_high_contrast = Crta okvir prozora i dijaloge u sistemskim bojama kada je visoki kontrast Windowsa uključen; terminal zadržava svoju paletu. „false“ zanemaruje podešavanje operativnog sistema.
settings-doc-ui-dpi_aware = Prati faktor skaliranja ekrana; „false“ crta samo u sopstvenoj razmeri interfejsa.
settings-doc-ui-renderer = Koji renderer crta prozor: „auto“, „gpu“ ili „cpu“.
settings-doc-ui-sidebar_width = Širina stabla sesija, u pikselima.
settings-doc-ui-display_backend = Koji prikazni server prozor koristi.
settings-doc-ui-status_bar = Traka na dnu prozora sa stanjem veze, veličine i prenosa.
settings-doc-ui-home_tab = Prikaži zakačenu karticu Početak kao prvu karticu.
settings-doc-ui-background_activity = Prikaži oznaku kada kartica u pozadini primi izlaz ili završi rad.
settings-doc-ui-overlay_key = Taster koji prikazuje preklop sa vremenom kadra / ulaz→piksel / RSS.
settings-doc-ui-session_browser_key = Kombinacija koja fokusira filter pregledača sesija; prvo otvara sklopljenu bočnu traku.
settings-doc-ui-sidebar_toggle_key = Kombinacija koja sklapa bočnu traku i vraća je (Prikaz → Prikaži bočnu traku).
settings-doc-ui-tooltip_delay_ms = Koliko pokazivač miruje na ivici bočne trake pre nego što se pojavi opis; 0 ga prikazuje odmah.
settings-doc-ui-search_key = Kombinacija koja otvara pretragu istorije terminala.
settings-doc-ui-help_key = Taster koji otvara panel pomoći; "Esc" ga zatvara.
settings-doc-ui-quick_connect_key = Kombinacija koja daje tastaturu polju za pretragu u bočnoj traci.
settings-doc-ui-parallel_key = Kombinacija koja otvara dijalog za paralelno izvršavanje (Alati → Pokreni na više hostova…).
settings-doc-ui-tunnels_key = Kombinacija koja otvara panel tunela (Alati → Tuneli…).
settings-doc-ui-reload_ssh_config_key = Kombinacija koja ponovo čita SSH konfiguraciju i obeleživače i osvežava bočnu traku.
settings-doc-ui-command_palette_key = Kombinacija koja otvara paletu komandi (sve postojeće radnje, sa pretragom).
settings-doc-ui-menu_bar_key = Kombinacija koja otvara meni sa istaknutom prvom omogućenom stavkom.
settings-doc-ui-focus_region_key = Kombinacija koja prebacuje tastaturu na sledeću oblast fokusa — Terminal, Stablo, Kartice.
settings-doc-ui-focus_region_back_key = Kombinacija koja prebacuje tastaturu na prethodnu oblast fokusa.
settings-doc-ui-search_max_rows = Pretražuje samo najnovije redove. 0 pretražuje celu istoriju.
settings-doc-ui-search_regex = Da li je obrazac pretrage istorije regularni izraz.
settings-doc-ui-search_case_sensitive = Da li pretraga istorije razlikuje velika i mala slova.
settings-doc-ui-search_block_rows = Koliko redova pretraga istorije pročita u jednom kadru.
settings-doc-ui-filter_max_rows = Koliko redova stablo sesija crta posle filtriranja; ostali su prebrojani, ne sakriveni ("emt hosts" i dalje navodi sve hostove).
settings-doc-ui-split_min_cols = Koliko kolona može imati manja polovina podele jedna pored druge; podela se odbija ispod ovoga.
settings-doc-ui-split_min_rows = Koliko redova može imati manja polovina podele jedna iznad druge; podela se odbija ispod ovoga.
settings-doc-ui-layout_save_debounce_ms = Koliko prozor čeka posle izmene pre nego što upiše fajl rasporeda.
settings-doc-ui-dialog_list_rows = Koliko stavki prikazuje red liste u panelu odjednom; ostalima se stiže strelicama.
settings-doc-ui-note_ms = Koliko dugo prolazna poruka (zumiranje, odbijanje, rezervno rešenje) ostaje na donjoj traci, u ms; 0 = do sledeće poruke.
settings-doc-ui-rss_log_seconds = Koliko često se RSS upisuje u dnevnik; 0 isključuje merenje.
settings-doc-ui-animations = Da li prozor koristi kratke animacije. Sistemsko podešavanje "smanji pokret" ih uvek isključuje.
settings-doc-ui-animation_ms = Koliko traju prelazi u interfejsu, na primer klizanje panela, u milisekundama; 0 ih isključuje.
settings-doc-ui-confirm_quit = Da li prozor pita pre nego što se zatvori.
settings-doc-ui-show_unsupported_algo_banner = Da li prozor upozorava da host nudi samo stare algoritme.
settings-doc-ui-spacing_unit = Veličina mreže razmaka prozora, u pikselima.
settings-doc-ui-density = Menja unutrašnje margine i visinu reda.
settings-doc-ui-type_scale = Tri veličine teksta interfejsa u pt, od najmanje do najveće.
settings-doc-ui-font_weights = Dve debljine slova interfejsa; samo najveći stepen je podebljan.
settings-doc-ui-focus_ring = Uvek vidljiv prsten fokusa.
settings-doc-ui-focus_ring_px = Širina prstena fokusa, u pikselima.
settings-doc-ui-border_units = Širina ivice panela, u jedinicama razmaka.
settings-doc-ui-corner_radius = Poluprečnik uglova u pikselima za zaobljene površine; 0 = oštri uglovi.
settings-doc-ui-double_click_ms = Vreme u kojem dva klika na isti cilj čine jedan gest.
settings-doc-ui-toolbar_icon_px = Ivica ikone dugmeta na paleti u pikselima, pre razmere interfejsa.
settings-doc-ui-toolbar_label_px = Veličina natpisa dugmeta na paleti u pikselima, pre razmere interfejsa.
settings-doc-ui-small_icon_px = Ivica ikone u kartici ili polju, u pikselima, pre razmere interfejsa.
settings-doc-ui-side_tab_icon_px = Ivica ikone u traci bočnih kartica, u pikselima, pre razmere interfejsa.
settings-doc-ui-tree_icon_px = Ivica ikone u redu stabla sesija, u pikselima, pre razmere interfejsa.
settings-doc-ui-side_tab_width = Širina trake bočnih kartica uz levu ivicu u pikselima; 0 sakriva traku; podrazumevana presavijena širina je 32.
settings-doc-ui-splitter_hit_px = Širina zone hvatanja razdelnika bočne trake u pikselima, centrirana na ivici.
settings-doc-ui-scrollbar_width = Širina klizača u pikselima; klizač terminala je ograničen unutrašnjom marginom terminala.
settings-doc-ui-sidebar_max_fraction = Najveća širina do koje se bočna traka može razvući, kao deo širine prozora (0,1 do 0,9).
settings-doc-ui-sidebar_collapsed = Sklopi bočnu traku do kraja; traka bočnih kartica ostaje.
settings-doc-ui-sidebar_auto_collapse = Sklopi bočnu traku sam kada je prozor uzak, i vrati širinu koju ste ostavili kada prozor ponovo poraste.
settings-doc-ui-sidebar_source = Šta bočna traka navodi: obeleživače koje ste izabrali, ili obeleživače i sve hostove iz ~/.ssh/config.
settings-doc-ui-sidebar_sort = Kako bočna traka ređa hostove i fascikle: vaš redosled (prevlačenjem), po imenu A–Z ili Z–A, ili hostove po adresi.
settings-doc-ui-sidebar_folders_first = Podfascikle prikazuj iznad hostova u bočnoj traci.
settings-doc-ui-sidebar_filter_mode = Kako pretraga bočne trake poredi: samo tačan niz slova u imenu ili adresi, ili i imena u kojima su ta slova razdvojena drugim.
settings-doc-ui-sidebar_import_offered = Da li je jednokratna ponuda za uvoz hostova koje je bočna traka nekad prikazivala već data; prozor to upisuje da se ponuda da samo jednom.
settings-doc-ui-onboarding_started = Da li je opcioni vodič pri prvom pokretanju započet.
settings-doc-ui-onboarding_do_not_show = Da li se opcioni vodič pri prvom pokretanju automatski skriva.
settings-doc-ui-onboarding_import_hosts_done = Da li je korak uvoza hostova završen ili preskočen.
settings-doc-ui-onboarding_connect_done = Da li je korak povezivanja sa hostom završen ili preskočen.
settings-doc-ui-onboarding_find_files_done = Da li je SFTP korak za pronalaženje fajlova završen ili preskočen.
settings-doc-ui-recent_connections = Da li se nedavne veze prikazuju na početnoj stranici.
settings-doc-ui-password_reveal_s = Koliko dugo panel hosta prikazuje sačuvanu lozinku pre nego što je ponovo sakrije. Prikaz nikad ne kopira lozinku — to radi samo dugme Kopiraj.
settings-doc-ui-menu_bar_height = Visina trake menija (Terminal, Sesije, Prikaz, …) u pikselima; 0 je sakriva.
settings-doc-ui-toolbar_height = Visina trake sa ikonama u pikselima; 0 je sakriva.
settings-doc-ui-quick_connect_height = Visina trake za pretragu u bočnoj traci u pikselima; 0 je sakriva.
settings-doc-ui-tab_bar_height = Visina trake sa karticama sesija u pikselima; 0 je sakriva.
settings-doc-ui-status_bar_height = Visina statusne trake u pikselima; 0 je sakriva.
settings-doc-ui-tree_row_height = Visina jednog reda u stablu sesija u pikselima.
settings-doc-ui-tree_indent = Uvlačenje po nivou stabla sesija u pikselima.
settings-doc-ui-tree_badges = Prikaži značke hosta u stablu sesija.
settings-doc-ui-tree_badges_max = Koliko znački crta jedan red stabla pre nego što se ostale sažmu u "+N".
settings-doc-ui-chrome_font_pt = Veličina fonta menija, palete, kartica i statusnog teksta u pt.
settings-doc-ui-text_gamma = Kriva pokrivenosti natpisa interfejsa; 1.0 je identitet.
settings-doc-ui-tree_visible_rows = Redovi stabla sesija koji staju; 0 = koliko god bočna traka može da primi.
settings-doc-ui-chrome_bg = Boja iza sopstvenog okvira prozora.
settings-doc-ui-menu_bar_bg = Boja iza trake menija, kao #rrggbb; prazno koristi boju teme.
settings-doc-ui-toolbar_bg = Boja iza palete sa alatkama, kao #rrggbb; prazno koristi boju teme.
settings-doc-ui-quick_connect_bg = Boja iza trake za pretragu u bočnoj traci; prazno koristi boju teme.
settings-doc-ui-sidebar_bg = Boja iza stabla sesija.
settings-doc-ui-tab_bar_bg = Boja iza kartica sesija; prazno koristi boju teme.
settings-doc-ui-tab_active_bg = Aktivna kartica, usklađena sa terminalom.
settings-doc-ui-tab_inactive_bg = Boja kartice sesije koja nije u prvom planu; prazno koristi boju teme.
settings-doc-ui-status_bar_bg = Boja iza statusne trake, kao #rrggbb; prazno koristi boju teme.
settings-doc-ui-status_date_bg = Boja datuma u statusnoj traci.
settings-doc-ui-status_time_bg = Boja sata u statusnoj traci.
settings-doc-ui-status_path_bg = Boja putanje u statusnoj traci.
settings-doc-ui-text_primary = Boja sopstvenog teksta prozora.
settings-doc-ui-text_muted = Boja sekundarnog teksta prozora.
settings-doc-ui-font_family = Font menija, dugmadi i dijaloga. Kad je prazno, Inter koji dolazi uz program.
settings-doc-ui-text_on_accent = Boja teksta koji se piše na akcentnoj boji.
settings-doc-ui-accent = Jedna akcentna boja: izbor, aktivna kartica, fokus.

# terminal
settings-doc-terminal-font_family = Font terminala. Koriste se samo fontovi jednake širine znakova; kad je prazno, JetBrains Mono koji dolazi uz program.
settings-doc-terminal-font_fallback = Fontovi za znakove koje font terminala nema, odvojeni zarezom. Kad je prazno, program bira sam.
settings-doc-terminal-font_size = Veličina fonta terminala, u tačkama.
settings-doc-terminal-px_per_pt = Fizički pikseli po tački (96/72 pri razmeri 100%).
settings-doc-terminal-atlas_dim = Ivica atlasa glifova u pikselima; tekstura je dim² R8.
settings-doc-terminal-line_height = Visina reda, kao umnožak veličine fonta.
settings-doc-terminal-font_ligatures = Spaja parove znakova kao što su "->" i "==" u jedan simbol kada font to podržava.
settings-doc-terminal-cell_aspect_ratio = Odnos širine i visine ćelije; množilac prirodnog pomaka fonta, pa 1.0 ne ostavlja razmak između dva glifa.
settings-doc-terminal-padding_px = Margina oko mreže, sa sve četiri strane; prvi znak ne dodiruje traku sa karticama.
settings-doc-terminal-subpixel_steps = Koliko vodoravnih faza mreža terminala koristi za podpikselno pozicioniranje; 1 drži svaki glif na celom pikselu.
settings-doc-terminal-fallback_advance_em = Koliko je širok znak, kao deo veličine fonta, kada font nema "0" za merenje; vrednost se upisuje u dnevnik kada se koristi.
settings-doc-terminal-scrollback_lines = Koliko redova skrollovanja se drži u memoriji; 0 znači koliko stane.
settings-doc-terminal-scrollback_spill_lines = Iznad ovoga ide na disk.
settings-doc-terminal-scrollback_hot_lines = Koliko najnovijih redova istorije ostaje kao obični redovi.
settings-doc-terminal-shell_marks_max = Najviše koliko redova može nositi "OSC 133" oznake; 0 = bez oznaka.
settings-doc-terminal-scrollback_block_lines = Koliko redova sadrži jedan sažet blok istorije.
settings-doc-terminal-scrollback_spill_dir = Gde ide fajl istorije; prazno = folder stanja.
settings-doc-terminal-scroll_on_output = Automatsko pomeranje samo ako je korisnik na dnu.
settings-doc-terminal-scroll_on_keystroke = Pritisak tastera koji stiže do ljuske vraća prikaz na dno.
settings-doc-terminal-scrollbar = Kada se crta klizač terminala.
settings-doc-terminal-scrollbar_fade_ms = Koliko klizač ostaje posle pomeranja kada je podešavanje klizača „auto“; 0 = nikad ga ne prikazuj na dnu.
settings-doc-terminal-cursor_style = Oblik kurzora.
settings-doc-terminal-cursor_blink = Kursor treperi; isključite za postojan kursor.
settings-doc-terminal-cursor_blink_ms = Koliko dugo je kurzor vidljiv pre nego što zatreperi, u milisekundama.
settings-doc-terminal-copy_on_select = Kopiraj čim se izbor promeni.
settings-doc-terminal-bracketed_paste = Da li se umetanje najavljuje oznakama za umetanje u zagrade.
settings-doc-terminal-drop_action = Šta spuštanje fajla na terminal radi: upiše njegovu putanju, ili ga pošalje.
settings-doc-terminal-paste_checks = Koje se provere lepljenja rade pre potvrde rizičnog lepljenja.
settings-doc-terminal-paste_confirm_risky = Pitaj pre lepljenja u kojem je analizator nešto našao.
settings-doc-terminal-paste_default_button = Koje dugme pritiska Enter u pitanju o lepljenju: Otkaži ili Nalepi.
settings-doc-terminal-mouse_reporting = Šalji 1006 događaje serveru.
settings-doc-terminal-mouse_bypass_modifier = Taster modifikator koji vraća pokazivač prozoru dok program traži izveštaje miša; "none" znači da program zadržava miša i da se sopstveno rukovanje prozora (izbor, kontekstni meni) ne može dostići.
settings-doc-terminal-mouse_motion_max_hz = Koliko izveštaja o kretanju u sekundi sme da primi program koji traži svako kretanje; izveštaji se i deduplikuju na ćeliju (na piksel u kodiranju 1016), jer nesputan 1003 tok zasićuje kanal.
settings-doc-terminal-alt_scroll = Točkić nad alternativnim ekranom šalje tastere kursora kada program nije tražio miša (xtermov režim 1007).
settings-doc-terminal-focus_reporting = Javi programu koji je to tražio da je prozor dobio ili izgubio fokus (xtermov režim 1004).
settings-doc-terminal-bell = Šta se dešava kada zazvoni zvono terminala.
settings-doc-terminal-default_shell = Program koji pokreće lokalni terminal; prazno koristi $SHELL ili COMSPEC.
settings-doc-terminal-shell_login = Pokreni ljusku sa login zastavicom.
settings-doc-terminal-shell_integration = Pokreni lokalnu ljusku sa skriptama za integraciju sa ljuskom (auto = da, off = ne).
settings-doc-terminal-max_fps = Najveća brzina kadrova kojom se terminal redraw-uje.
settings-doc-terminal-quit_key = Kombinacija koja zatvara prozor; Ctrl+C ostaje prekid za program.
settings-doc-terminal-italic_slant = Koliko je vrh ćelije iskošen u stranu, u ćelijama; 0 isključuje nagib.
settings-doc-terminal-bold_offset_px = Koliko se podebljan glif crta drugi put udesno, u fizičkim pikselima; 0 isključuje veštačko podebljanje.
settings-doc-terminal-underline_offset_px = Koliko ispod dna ćelije se crta podvlaka, u fizičkim pikselima.
settings-doc-terminal-decor_thickness_px = Debljina nacrtane linije (podvlaka, precrtavanje, nadvlaka) u fizičkim pikselima.
settings-doc-terminal-text_gamma = Kriva pokrivenosti glifova terminala; 1.0 je identitet, a ispod 1.0 stanjuje poteze.
settings-doc-terminal-text_gamma_2x = Gama krive pokrivenosti na dvostrukoj veličini fonta; kriva pada između te dve kako veličina raste.
settings-doc-terminal-text_gamma_inverted = Gama krive pokrivenosti za tamno pismo na svetloj podlozi; kriva se bira po nizu.
settings-doc-terminal-text_gamma_inverted_2x = Gama krive pokrivenosti na dvostrukoj veličini fonta, za tamno pismo na svetloj podlozi.
settings-doc-terminal-text_contrast = Koliko kriva pokrivenosti podiže sredinu a ne pomera nijedan kraj.
settings-doc-terminal-close_tab_key = Kombinacija koja zatvara aktivnu karticu (i prozor ako je bila poslednja); "ctrl+w" je readline-ov backward-kill-word, pa nije podrazumevana.
settings-doc-terminal-max_sequence_len = Zaštita od DoS napada: najveća dužina ESC/DCS niza.
settings-doc-terminal-grapheme_clustering = Terminal obrađuje klastere grafema (režim 2027) i to javlja kada program pita.
settings-doc-terminal-osc_colors = Šta program sme da radi sa paletom: da je menja, da samo odgovara na pitanja o njoj ili ništa.
settings-doc-terminal-hyperlinks = Prati veze koje program otvara (OSC 8); false čita niz i ignoriše ga.
settings-doc-terminal-hyperlink_table_max = Koliko veza sesija drži odjednom; najstarija odlazi kada je tabela puna.
settings-doc-terminal-cwd_tracking = Prati radni folder koji program javlja (OSC 7); tiha statusna linija ne prikazuje putanju.
settings-doc-terminal-osc52_max_bytes = Ograničenje klipborda preko OSC 52.
settings-doc-terminal-osc52_require_confirm = Pitaj pre uvoza sa servera.
settings-doc-terminal-osc52_allow_read = Dozvoli serveru da čita klipbord (OSC 52); false odbija svako čitanje.
settings-doc-terminal-copy_max_bytes = Koliko se kopira bez pitanja.
settings-doc-terminal-reflow = Da li se tekst prelama ponovo kada se promeni veličina prozora.
settings-doc-terminal-reflow_budget_ms = Koliko se preslaganja radi po kadru.
settings-doc-terminal-double_click_word_chars = Znaci koji su deo reči (dvoklik ih bira zajedno sa rečju).
settings-doc-terminal-selection_drag = Šta običan prevlačenje bira: tok teksta ili pravougaonik.
settings-doc-terminal-copy_mode_keys = Da li je dostupan režim kopiranja prozora (vi tasteri nad istorijom).
settings-doc-terminal-copy_mode_key = Kombinacija koja ulazi u režim kopiranja.
settings-doc-terminal-right_click_action = Ctrl+desni klik uvek otvara meni, a Shift+desni klik uvek lepi, bez obzira na ovo.
settings-doc-terminal-middle_click = Alt+srednji klik UVEK kopira, bez obzira na ovo.
settings-doc-terminal-wheel_lines = Redova po koraku točkića; Ctrl+točkić zumira deo prozora na koji je poslednje kliknuto, a Shift+točkić pomera stranicu, i nijedno ne koristi ovo.
settings-doc-terminal-wheel_multiplier = Množilac brzine pomeranja; 2.0 je stranica po koraku. Ne koriste ga ni Ctrl+točkić ni Shift+točkić.
settings-doc-terminal-font_zoom_step = Faktor kojim jedan korak Ctrl+točkića množi font ili interfejs; smanjivanje deli njime, pa isti faktor služi oba smera i ne mogu se razići.
settings-doc-terminal-min_font_size = Najmanji font do kojeg Ctrl+točkić sme da stigne, u istoj jedinici kao veličina fonta terminala.
settings-doc-terminal-max_font_size = Najveći font do kojeg Ctrl+točkić sme da stigne.
settings-doc-terminal-zoom_in_key = Kombinacija koja povećava deo prozora na koji je poslednje kliknuto za jedan korak: font terminala kada je kliknut terminal, razmera celog interfejsa u ostalim slučajevima.
settings-doc-terminal-zoom_out_key = Kombinacija koja smanjuje deo prozora na koji je poslednje kliknuto za jedan korak: font kada je kliknut terminal, inače interfejs.
settings-doc-terminal-zoom_reset_key = Kombinacija koja vraća deo prozora na koji je poslednje kliknuto na njegovo podešavanje — font terminala kada je kliknut terminal, inače razmera interfejsa.
settings-doc-terminal-split_vertical_key = Kombinacija koja deli aktivno okno jedno pored drugog; deljenje se odbija ako bi bilo koja polovina imala manje od najmanjeg broja kolona.
settings-doc-terminal-split_horizontal_key = Kombinacija koja deli aktivno okno na dve polovine jednu iznad druge; deljenje se odbija ako bi bilo koja polovina imala manje od najmanjeg broja redova.
settings-doc-terminal-broadcast_key = Kombinacija koja uključuje i isključuje slanje unosa u sva okna. MultiExec u svako izabrano okno šalje i tastere terminala, uključujući Ctrl+C.
settings-doc-terminal-new_tab_key = Kombinacija koja otvara novu karticu, kao dugme +.
settings-doc-terminal-next_tab_key = Kombinacija koja prelazi na sledeću karticu, kružno.
settings-doc-terminal-prev_tab_key = Kombinacija koja prelazi na prethodnu karticu, kružno.
settings-doc-terminal-next_pane_key = Kombinacija koja prebacuje fokus na sledeće okno kartice, redom čitanja.
settings-doc-terminal-prev_pane_key = Kombinacija koja prebacuje fokus na prethodno okno kartice, redom čitanja.
settings-doc-terminal-swap_pane_next_key = Kombinacija koja menja mesto fokusiranog okna sa sledećim, redom čitanja.
settings-doc-terminal-swap_pane_prev_key = Kombinacija koja menja mesto fokusiranog okna sa prethodnim, redom čitanja.
settings-doc-terminal-new_window_key = Kombinacija koja otvara nov prozor ovog procesa sa novom lokalnom ljuskom.
settings-doc-terminal-detach_pane_key = Kombinacija koja premešta fokusirano okno u novi prozor ovog procesa, sa pokrenutom sesijom.
settings-doc-terminal-paste_key = Kombinacija koja lepi klipbord u aktivni terminal.
settings-doc-terminal-copy_key = Kombinacija koja kopira izbor u klipbord.
settings-doc-terminal-select_all_key = Kombinacija koja bira celu istoriju i ceo ekran.
settings-doc-terminal-select_to_line_start_key = Kombinacija koja bira od kursora do početka njegovog reda.
settings-doc-terminal-select_to_line_end_key = Kombinacija koja bira od kursora do kraja njegovog reda.
settings-doc-terminal-clear_scrollback_key = Kombinacija koja briše istoriju; ekran ostaje.
settings-doc-terminal-prev_prompt_key = Kombinacija koja pomera prikaz na prethodni prompt.
settings-doc-terminal-next_prompt_key = Kombinacija koja pomera prikaz na sledeći prompt.
settings-doc-terminal-rerun_key = Kombinacija koja vraća poslednju naredbu u red, bez izvršavanja.
settings-doc-terminal-mark_prompt_key = Kombinacija koja označava kursorov red kao prompt i ne šalje ništa.
settings-doc-terminal-clipboard_timeout_ms = Koliko čitanje klipborda čeka program koji ga poseduje pre nego što odustane, u milisekundama.
settings-doc-terminal-clipboard_clear_s = Koliko lozinka kopirana iz panela hosta ostaje u klipbordu pre brisanja.
settings-doc-terminal-underlines = Koje podvlake terminal crta: "none", "distinct" (samo one koje se razlikuju od veza) ili "all".
settings-doc-terminal-url_detection = Da li URL u izlazu postaje link.
settings-doc-terminal-palette = Šesnaest ANSI boja terminala, njegov tekst, pozadina i kursor; uzima se iz tabele tema samog prozora.
settings-doc-terminal-foreground = Boja običnog teksta. Kad je prazno, boja iz palete terminala.
settings-doc-terminal-background = Boja iza teksta. Kad je prazno, boja iz palete terminala.
settings-doc-terminal-cursor_color = Boja kursora. Kad je prazno, boja iz palete terminala.
settings-doc-terminal-selection_color = Boja pozadine izabranog teksta, kao #rrggbb; prazno koristi boju teme.
settings-doc-terminal-search_current = Trenutno pronađena pozicija pretrage.
settings-doc-terminal-search_match = Kako se prikazuju ostala podudaranja pretrage.
settings-doc-terminal-dim_bold = Kako se crta prigušen podebljan znak.
settings-doc-terminal-bold_is_bright = SGR 1 na boji 0-7 koristi svetlu kolonu palete.
settings-doc-terminal-syntax_on_alt_screen = Istakni sintaksu u programu preko celog ekrana (vim, htop, less), koji crta alternativni ekran.
settings-doc-terminal-syntax_overrides_colors = Prefarbaj ćelije koje je program sam obojio (ls --color, git diff, grep --color).
settings-doc-terminal-syntax_skip_first_line = Ne ističi prvi vidljivi red, da se prompt ne prefarba ispod vas.
settings-doc-terminal-syntax = Definicija isticanja sintakse koju terminal koristi; "none" je isključuje, a "syntax" samog obeleživača nadjačava ovo za sesiju koju otvara.
settings-doc-terminal-url_underline = Podvuci URL-ove koje isticanje nađe (slot Underline; definicija koja u taj slot stavi nešto drugo gubi i to).
settings-doc-terminal-url_allow_file = Da li klik na file: vezu u terminalu sme da otvori tu datoteku na ovom računaru; isključeno podrazumevano, jer udaljeni izlaz može imenovati bilo koju lokalnu putanju.
settings-doc-terminal-url_open_modifier = Modifikator potreban da se URL otvori klikom: "ctrl" ili "none" — što znači da se URL nikad ne otvara, jer je običan klik izbor.
settings-doc-terminal-sync_output_timeout_ms = Koliko dugo terminal držei kadar dok program traži sinhronizovani izlaz (DEC režim 2026), u milisekundama; 0 znači da drži kadar dok program ne poništi režim.

# ssh
settings-doc-ssh-save_passwords = GLAVNI prekidač: pita prvi put, posle toga ne.
settings-doc-ssh-offer_save_typed = Ponudi čuvanje interaktivne SSH komande unete u lokalni terminal kao sesije.
settings-label-ssh-typed_ssh_never_hosts = Ne nuditi za ove unete SSH hostove
settings-doc-ssh-typed_ssh_never_hosts = Hostovi za koje je ponuda trajno odbijena.
settings-doc-ssh-password_policy = Podrazumevano pravilo za ukucanu lozinku na hostovima bez sopstvenog izbora: "always" je čuva, "ask" pita svaki put, "never" je ne čuva.
settings-doc-ssh-max_auth_attempts = Koliko puta se autentifikacija ponavlja pre nego što sesija bude prekinuta.
settings-doc-ssh-password_cache_idle_s = Koliko dugo zapamćena lozinka ostaje u memoriji ove sesije bez korišćenja (0 = zauvek).
settings-doc-ssh-connect_timeout_ms = Vremensko ograničenje uspostavljanja veze.
settings-doc-ssh-connection_attempts = Koliko puta se veza pokuša pre nego što se prijavi kao neuspela.
settings-doc-ssh-auto_reconnect = Sama ponovo povezuje prekinutu sesiju, uz zadržavanje njene kartice.
settings-doc-ssh-reconnect_base_ms = Prvo čekanje pre ponovnog pokušaja isprekinute sesije, u milisekundama.
settings-doc-ssh-reconnect_max_ms = Najduže čekanje između dva pokušaja ponovnog povezivanja, u milisekundama.
settings-doc-ssh-keepalive_interval_secs = Koliko često se sesija održava živa, u sekundama; 0 isključuje.
settings-doc-ssh-keepalive_retries = Koliko neodgovorenih keepalive poruka se pošalje pre nego što sesija bude prekinuta.
settings-doc-ssh-store_known_hosts = Da li se nepoznat ključ hosta upisuje u fajl poznatih ključeva.
settings-doc-ssh-host_key_changed = Šta raditi kada se ključ hosta promeni.
settings-doc-ssh-accept_and_log_hosts = Hostovi, po tačnom imenu, za koje je dozvoljeno prihvati i zapiši; svi ostali pitaju.
settings-doc-ssh-allow_legacy_algorithms_per_host = Da li host može da koristi SHA-1, postavljeno samo za taj host.
settings-doc-ssh-legacy_algorithms = Da li se serveru nude slabe stare algoritmi.
settings-doc-ssh-forward_agent = Da li se agent prosleđuje udaljenom hostu.
settings-doc-ssh-x11_forwarding = Da li se X11 prikaz prosleđuje udaljenom hostu.
settings-doc-ssh-control_master = Ponovo koristi jednu potvrđenu SSH vezu za odgovarajuće terminalske sesije, SFTP i tunele u ovom prozoru.
settings-doc-ssh-sftp_subsystem = Da li se traži SFTP podsistem; false koristi pokretanje sftp-a.
settings-doc-ssh-channel_window_size = Veličina prozora koju kanal traži, kako kaže RFC 4254.
settings-doc-ssh-compression = Da li se sesija kompresuje zlib-om.
settings-doc-ssh-io_chunk_bytes = Koliko bajtova se čita i piše u soket u jednom koraku.
settings-doc-ssh-kbdint-max_exchanges = Tvrdo ograničenje (GHSA-g9g7-5cgw-6v28).
settings-doc-ssh-kbdint-max_prompts = Najviše krugova pitanja koje server sme da postavi pri prijavi preko tastature pre nego što se pokušaj odustane.
settings-doc-ssh-kbdint-max_prompt_len = Najduži tekst koji prompt za klavijatursku interakciju može da nosi.
settings-doc-ssh-kbdint-reuse_saved_password = Koristi sačuvanu lozinku za kbdint.
settings-doc-ssh-kbdint-total_timeout_s = Koliko razmena tastaturom (keyboard-interactive) sme da traje pre nego što povezivanje odustane.
settings-doc-ssh-jump_max_depth = Koliko skok-hostova sme imati lanac "ProxyJump" (dublji lanac se odbija pre prvog povezivanja).
settings-doc-ssh-remote_keys_max_accounts = Koliko naloga servera prikazuje pregled ključeva servera kada si povezan kao root (ostali se samo broje, ne prikazuju).
settings-doc-ssh-remote_keys_backups = Koliko rezervnih kopija datoteke authorized_keys Emuterra čuva na serveru posle izmene (uklanjaju se samo njegove kopije).
settings-doc-ssh-remote_keys_parallel = Koliko hostova jednog foldera pregled ključeva servera čita istovremeno.
settings-doc-ssh-keygen_type = Vrsta ključa koju generiše rotacija.
settings-doc-ssh-key_scope = Da li hostovi direktno u jednom folderu bočne trake dele jedan ključ ili svaki host ima svoj.

# secrets
settings-doc-secrets-vault-idle_lock_seconds = Koliko sekundi otključan trezor sme da miruje pre nego što se sam zaključa; 0 ga nikad ne zaključava.
settings-doc-secrets-vault-remember = Zapamti glavnu lozinku trezora na ovom računaru, zapečaćenu za ovog korisnika; isključivanje je zaboravlja.
settings-doc-secrets-backend = Gde idu sačuvane lozinke: OS keyring, šifrovani fajl trezora, ili ono od to dvoje što ova mašina može da koristi.

# tunnels
settings-doc-tunnels-default_bind = Adresa vezivanja; podrazumevano nikad 0.0.0.0.
settings-doc-tunnels-max_parallel = Koliko tunela istovremeno.
settings-doc-tunnels-auto_start_on_session = Tuneli se pokreću sa sesijom.
settings-doc-tunnels-reconnect = Da li se ispreknuti tunel sam ponovo otvara.
settings-doc-tunnels-reconnect_backoff_ms = Razmak pre ponovnog otvaranja.
settings-doc-tunnels-reconnect_max_backoff_ms = Najduže koliko razmak ponovnog povezivanja sme da čeka.
settings-doc-tunnels-metrics_window_s = Koliko sekundi saobraćaja drži linijski grafikon.
settings-doc-tunnels-expose_bind_warning = Upozori na vezivanje van 127.0.0.1.
settings-doc-tunnels-socks_auth = Kako -D proksi proverava klijente: nikako, ili korisničkim imenom i lozinkom.
settings-doc-tunnels-connect_timeout_ms = Koliko kanal tunela sme da se otvara.
settings-doc-tunnels-max_connections_per_tunnel = Koliko veza jedan tunel opslužuje istovremeno.
settings-doc-tunnels-default_remote_bind = Adresa vezivanja na serveru za -R tunel; podrazumevano nikad 0.0.0.0.

# transfer
settings-doc-transfer-profile = Koji profil prenosa koristi prenos.
settings-doc-transfer-max_files = Tvrdi plafon fajlova u toku.
settings-doc-transfer-global_max_files = Tvrdi plafon fajlova u toku preko svih hostova odjednom.
settings-doc-transfer-parallel_files = Koliko fajlova red istovremeno prenosi.
settings-doc-transfer-max_chunks_per_file = Koliko delova jednog fajla se prenosi istovremeno.
settings-doc-transfer-max_channels = SFTP kanala po sesiji.
settings-doc-transfer-pipeline_depth = Zahteva u letu po kanalu.
settings-doc-transfer-max_ssh_connections = Dodatne SSH veze.
settings-doc-transfer-multiconn-server_budget = Dodatnih transporta po hostu.
settings-doc-transfer-chunk_size_kb = Veličina svakog dela na koje se fajl deli pri prenosu, u KiB; veći delovi odgovaraju brzim vezama.
settings-doc-transfer-small_file_kb = Veličina ispod koje se fajl prenosi kao jedan mali posao.
settings-doc-transfer-stream_threshold_kb = Veličina iznad koje se fajl prenosi u strumu umesto da se prvo preuzme.
settings-doc-transfer-max_memory_mb = Najviše memorije koju prenosi mogu zauzeti, u megabajtima.
settings-doc-transfer-max_packet_kb = Najveći SFTP paket koji ovaj klijent čita.
settings-doc-transfer-request_kb = Najveći SFTP zahtev koji ovaj klijent šalje.
settings-doc-transfer-priority_levels = Koliko nivoa prioriteta red prenosa nudi; viši nivo se opslužuje prvi.
settings-doc-transfer-rate_limit_bps = Ograničenje brzine prenosa, u bitovima u sekundi; 0 znači bez ograničenja.
settings-doc-transfer-rate_limit_scope = Da li je ograničenje brzine po sesiji ili zajedničko za sve.
settings-doc-transfer-rate_limit_burst_kb = Rafal pre ograničenja.
settings-doc-transfer-retry-max_attempts = Po fajlu i po delu.
settings-doc-transfer-retry-base_delay_ms = Prvo čekanje pre ponovnog pokušaja neuspešnog prenosa, u milisekundama.
settings-doc-transfer-retry-max_delay_ms = Najduže čekanje između dva pokušaja neuspešnog prenosa, u milisekundama.
settings-doc-transfer-retry-jitter = Koliko se čekanje između dva pokušaja randomizuje.
settings-doc-transfer-verify = Koliko se prenet fajl proverava.
settings-doc-transfer-checksum_algo = Algoritam kontrolnog zbira kojim se prenos proverava ("blake3" ili "crc32"); fajl podešavanja koji još navodi uklonjeni "xxh3" čita se sa podrazumevanim.
settings-doc-transfer-atomic_replace = Otpremanje preko .part + preimenovanje.
settings-doc-transfer-atomic_replace_space_threshold_mb = Preskoči atomsku zamenu iznad ovoga.
settings-doc-transfer-journal_interval_ms = Koliko često se napredak prenosa upisuje na disk. Promene u redu i završna stanja upisuju se odmah; ovaj interval važi za ažuriranje napretka.
settings-doc-transfer-journal_path = Lokacija žurnala; prazno = podrazumevani žurnal u keš folderu.
settings-doc-transfer-dir_cache_entries = Koliko foldera keš listanja drži.
settings-doc-transfer-dir_cache_ttl_ms = Koliko dugo se lista foldera drži, u milisekundama; 0 znači dok server ne kaže da se promenila.
settings-doc-transfer-cache_negative_ttl_ms = Pamti da „ne postoji“.
settings-doc-transfer-cache_strict = Da li klijent svaki put pita server o fajlu, čak i kada ga keš već zna.
settings-doc-transfer-prefetch = Pozadinsko preuzimanje metapodataka.
settings-doc-transfer-prefetch_batch = Koliko se stavki foldera čita unapred pri planiranju prenosa fascikle.
settings-doc-transfer-list_batch_size = Koliko stavki se traži u jednom listanju foldera.
settings-doc-transfer-timeout-idle_ms = Koliko dugo prenos može da stoji, u milisekundama; 0 znači da nikad ne prestaje.
settings-doc-transfer-timeout-stall_ms = Prekid veze bez napretka.
settings-doc-transfer-timeout-connect_ms = Vremensko ograničenje uspostavljanja veze.
settings-doc-transfer-adaptive-enabled = Da li kontroler prenosa prilagođava izmerenoj brzini.
settings-doc-transfer-adaptive-min_files = Najmanji broj fajlova za koji se koristi adaptivni kontroler.
settings-doc-transfer-adaptive-step_up = Koliko broj paralelnih tokova raste posle svakog zdravog intervala.
settings-doc-transfer-adaptive-interval_ms = Koliko često kontroler prenosa gleda izmerenu brzinu, u milisekundama.
settings-doc-transfer-adaptive-rtt_window = Prozor za RTT statistiku.
settings-doc-transfer-auto-rtt_threshold_ms = Iznad ovog vremena odziva prenos koristi više kanala.
settings-doc-transfer-auto-multiconn_file_mb = Fajlovi veći od ovoga koriste dodatne SSH veze.
settings-doc-transfer-file_list_limit = Koliko stavki jedno listanje foldera može da prikaže.
settings-doc-transfer-show_throughput = Prikaži brzinu u interfejsu.
settings-doc-transfer-confirm_before_overwrite = Pita pre nego što prenos zameni fajl koji već postoji na odredištu.
settings-doc-transfer-max_depth = Koliko nivoa kopirano stablo sme da ima.

# sftp
settings-doc-sftp-hidden_files = Prikazuje fajlove čija imena počinju tačkom u panelu fajlova.
settings-doc-sftp-double_click_action = Šta radi dvoklik na udaljeni fajl.
settings-doc-sftp-default_sort = Kolona po kojoj se sortira lista udaljenih fajlova.
settings-doc-sftp-view_mode = Kako se crta lista udaljenih fajlova.
settings-doc-sftp-local_start_dir = Početni folder levo.
settings-doc-sftp-remote_start_dir = Folder u kojem SFTP sesija počinje.
settings-doc-sftp-copy_mode = Šta se dešava kada odredišni fajl postoji. "newer" zamenjuje fajl samo ako je izvor noviji; "resume" nastavlja kraći odredišni fajl (prenos sa servera ili na server).
settings-doc-sftp-preserve_attributes = Zadrži dozvole i vremena.
settings-doc-sftp-follow_symlinks = Otvara cilj simboličke veze umesto same veze pri pregledu i prenosu.
settings-doc-sftp-show_owner = Da li vlasnik udaljenog fajla prikazuje kao svoj id i ime.
settings-doc-sftp-editor = Program koji menja udaljeni fajl (prazno koristi sistemski otvarač).
settings-doc-sftp-edit_poll_ms = Koliko često se menjani fajl proverava, u milisekundama.
settings-doc-sftp-download_dir = Gde preuzimanje završava (prazno pita).
settings-doc-sftp-mode = Kako se dolazi do udaljene strane: SFTP, SCP ili SFTP sa SCP rezervom.
settings-doc-sftp-transfer_mode = "binary" kopira bajtove neizmenjene; "ascii" pretvara završetke redova u prenosu.
settings-doc-sftp-follow_terminal_cwd = Prati radni folder koji terminal javlja.
settings-doc-sftp-diff_text_max_kb = Najveći fajl koji se poredi kao tekst (tekstualni diff).
settings-doc-sftp-copy_key = Kombinacija koja kopira izbor u drugo okno.
settings-doc-sftp-move_key = Kombinacija koja premešta izbor u drugo okno.
settings-doc-sftp-rename_key = Kombinacija koja preimenuje stavku pod kursorom.
settings-doc-sftp-new_folder_key = Kombinacija koja pravi novi folder.
settings-doc-sftp-delete_key = Kombinacija koja briše izbor.
settings-doc-sftp-refresh_key = Kombinacija koja ponovo traži listu od servera.
settings-doc-sftp-hidden_key = Kombinacija koja prikazuje ili sakriva skrivene stavke.
settings-doc-sftp-select_all_key = Kombinacija koja bira svaki red.
settings-doc-sftp-invert_key = Kombinacija koja bira sve što nije izabrano; ne sme biti kombinacija AI palete, koja je globalna i preklapa se sa ovim kontekstom.
settings-doc-sftp-filter_key = Kombinacija koja filtrira listu po imenu.
settings-doc-sftp-path_key = Kombinacija koja uređuje punu putanju.
settings-doc-sftp-parent_key = Kombinacija koja ide u nadređeni folder.
settings-doc-sftp-sync_key = Kombinacija koja sinhronizuje okno sa drugim.
settings-doc-sftp-sort_key = Kombinacija koja sortira listu po sledećoj koloni i smeru.
settings-doc-sftp-copy_selection_key = Kombinacija koja stavlja putanje izbora u klipbord.
settings-doc-sftp-paste_key = Kombinacija koja stavlja putanje iz klipborda u okno.

# parallel
settings-doc-parallel-default_parallel = Koliko hostova se podrazumevano izvršava istovremeno.
settings-doc-parallel-default_timeout_ms = Koliko dugo izvršavanje može da traje, u milisekundama; 0 znači koliko mu treba.
settings-doc-parallel-kill_on_failure = U paralelnom izvršavanju otkazuje komande koje još rade na drugim hostovima čim jedan host zakaže.
settings-doc-parallel-collect_stdout = Da li se izlaz svakog hosta prikuplja.
settings-doc-parallel-max_hosts = Najviše hostova u jednom izboru.
settings-doc-parallel-confirm_above = Pokretanje na više od ovoliko hostova traži drugo Pokreni; 0 = uvek potvrdi.
settings-doc-parallel-output_limit_bytes = Ograničenje izlaza po hostu.

# macro
settings-doc-macro-directory = Folder u kojem su fajlovi makroa; prazno = <config>/macros.
settings-doc-macro-wait_timeout_ms = Koliko čekanje na tekst sme da traje kada korak ne navodi vremensko ograničenje.
settings-doc-macro-max_call_depth = Koliko poziva makro sme da ugnezdi pre nego što ga reprodukcija odbije.
settings-doc-macro-record_mouse = Snimaj i pokrete miša, ne samo tastere.

# keyboard
settings-doc-keyboard-broadcast_enter_only = Samo Enter ide u svako okno.
settings-doc-keyboard-chord_timeout_ms = Koliko prefiks kombinacije na čekanju čeka pritisak koji je dovršava.
settings-doc-keyboard-paste_warning_kb = Upozorenje za veliko lepljenje.

# images
settings-doc-images-enabled = Da li se slike koje server šalje crtaju u tekstu.
settings-doc-images-protocols = Redosled kojim se protokoli slika isprobavaju.
settings-doc-images-max_width_cols = Najšire što se slika u tekstu može crtati, u kolonama; 0 znači bez ograničenja.
settings-doc-images-max_decode_bytes = Najveća slika koja se dekodira, u bajtovima.
settings-doc-images-max_concurrent = Koliko slika u tekstu može da se crta istovremeno.
settings-doc-images-max_memory_mb = Najviše memorije koju slike u tekstu mogu zauzeti, u megabajtima.
settings-doc-images-remote_enabled = Da li server sme da šalje slike.
settings-doc-images-placeholder = Tekst koji se crta tamo gde je slika odbijena; slobodan tekst — prazan niz ne crta ništa.
settings-doc-images-actions = Šta radi klik na umetnutu sliku.

# ai
settings-doc-ai-enabled = Da li je AI asistent uopšte dostupan.
settings-doc-ai-palette_key = Kombinacija koja otvara AI paletu.
settings-doc-ai-profile = Aktivni profil iz sopstvenog fajla profila AI-ja.
settings-doc-ai-permission = Kada agent mora da pita. Za host koji nije otvoren u prozoru pita se na svakom nivou.
settings-doc-ai-request_timeout_ms = Koliko dugo jedan zahtev modelu može trajati, u milisekundama.
settings-doc-ai-max_retries = Koliko puta se ponavlja zahtev koji je pao sa 429 ili 5xx.
settings-doc-ai-retry-base_delay_ms = Prvo čekanje pre ponovnog pokušaja neuspešnog zahteva, u milisekundama.
settings-doc-ai-retry-max_delay_ms = Najduže čekanje između dva pokušaja neuspešnog zahteva, u milisekundama.
settings-doc-ai-retry-jitter = Koliko se čekanje između dva pokušaja randomizuje.
settings-doc-ai-redact = Maskiraj ključeve/lozinke pre slanja.
settings-doc-ai-context_lines_default = Koliko redova terminala se šalje uz zahtev.
settings-doc-ai-context_max_bytes = Koliko bajtova konteksta se šalje uz zahtev.
settings-doc-ai-include_scrollback_search = Pošalji i rezultat pretrage AI-ju.
settings-doc-ai-audit = Da li se odluke asistenta upisuju u evidenciju.
settings-doc-ai-audit_path = Fajl dnevnika revizije; prazno = podrazumevani dnevnik revizije u folderu dnevnika.
settings-doc-ai-budget-max_tokens = Najviše tokena koje asistent sme da potroši u jednoj sesiji pre nego što prestane da pita model.
settings-doc-ai-budget-max_calls_per_session = Najviše zahteva koje asistent sme da pošalje modelu u jednoj sesiji.
settings-doc-ai-budget-max_cost_per_session_usd = Cena po sesiji.
settings-doc-ai-mcp-enabled = Da li se MCP server pokreće zajedno sa prozorom.
settings-doc-ai-mcp-transport = Kako se MCP server dostiže: preko stdio, ili osluškivanjem na portu koji navodi MCP podešavanje.
settings-doc-ai-mcp-listen = Adresa na kojoj MCP server sluša; samo za transport slušanja. Prazno = bez slušača.
settings-doc-ai-mcp-allow_remote_cleartext = Potvrđuje da je vezivanje MCP servera izvan petlje običan HTTP (žeton i odgovori su čitljivi na mreži); potrebno uz allow_remote.
settings-doc-ai-mcp-allow_remote = Da li MCP server sme da veže adresu koja nije petlja; takvo vezivanje traži i nosilac žetona.
settings-doc-ai-mcp-deny = MCP alati kojima se odmah odbija pristup.
settings-doc-ai-mcp-rules-deny = Komande koje MCP server odbija bez pitanja na svakom nivou osim onog koji ne gleda ovu listu.
settings-doc-ai-mcp-rules-destructive = Komande za koje se pita kada se pita samo za rizične.
settings-doc-ai-mcp-rules-safe = Komande koje se pokreću bez pitanja kada se pita samo za rizične.
settings-doc-ai-mcp-host_permission = Nivo dozvole po hostu ili fascikli, kao unosi host-ili-fascikla=nivo; najpreciznije poklapanje pobeđuje opšti nivo.
settings-doc-ai-mcp-grants = Šta agent sme bez ponovnog pitanja, kao unosi host=pravilo. Dodaje ih dugme „Uvek na ovom hostu" u prozoru za potvrdu; ukloni unos da bi te ponovo pitao.
settings-doc-ai-mcp-allow_hosts = Hostovi koje MCP server prihvata; prazno prihvata svaki host. Alat koji radi sa sesijom proverava host sesije, a ne argument host. Kada lista nije prazna, sesija čiji host ne može da se utvrdi se odbija, a lokalna sesija se prihvata samo kada lista navede local.
settings-doc-ai-mcp-quiet_ms = Koliko MCP čeka da izlaz ostane tih pre nego što se komanda u sesiji smatra završenom, u milisekundama.
settings-doc-ai-mcp-run_timeout_ms = Koliko MCP čeka komandu u sesiji ili izlaz, u milisekundama.
settings-doc-ai-mcp-badge_linger_ms = Koliko oznaka AI agenta ostaje na kartici posle završenog MCP poziva, u milisekundama.
settings-doc-ai-image_max_bytes = Veličina koju fajl slike sme da ima.

# serial
settings-doc-serial-ports = Serijski portovi koje treba otvoriti; prazno ih sam otvara.
settings-doc-serial-scan_usb = Da li se serijski portovi traže na USB busu.
settings-doc-serial-baud = Brzina serijskog porta, u bitovima u sekundi.
settings-doc-serial-parity = Da li serijski port koristi neparnu, parnu ili nijednu parnost.
settings-doc-serial-data_bits = Broj bitova podataka u svakom serijskom znaku (obično 8).
settings-doc-serial-stop_bits = Broj stop bitova koji završavaju svaki serijski znak (obično 1).
settings-doc-serial-flow_control = Kontrola toka serijskog porta.
settings-doc-serial-echo = Prikazuje otkucane znakove lokalno, za uređaje koji ih ne vraćaju.
settings-doc-serial-line_mode = Kako se otkucan unos šalje: "auto" odlučuje prema uređaju, "raw" šalje svaki taster, "line" šalje liniju na Enter.
settings-doc-serial-log_enabled = Da li se serijska sesija upisuje u fajlog.
settings-doc-serial-log_path = Prazno = <config>/serial-<port>.log.
settings-doc-serial-log_format = "raw" beleži bajtove kako stižu; "timestamped" stavlja vreme ispred svake linije.
settings-doc-serial-auto_reconnect = Sam ponovo otvara port kada se uređaj isključi i vrati.
settings-doc-serial-reconnect_delay_ms = Koliko dugo prozor čeka pre nego što ponovo otvori port, u milisekundama.

# update
settings-doc-update-url = Osnovni URL servera za ažuriranja; prazno znači bez provere i bez zahteva.
settings-doc-update-channel = Koje verzije program traži: samo završene ili i beta verzije.
settings-doc-update-check = Da li program sam proverava ima li nove verzije; provera koju zatražite nikad nije blokirana ovim.
settings-doc-update-check_interval_h = Sati između dve provere.
settings-doc-update-keep_previous = Da li se zamenjena verzija čuva, da bi se verzija koja se ne pokreće mogla vratiti.

# telemetry
settings-doc-telemetry-enabled = Ništa se ne šalje; panel O programu navodi stanje.
settings-doc-telemetry-crash_reports = Izveštaji o padu: upiši fajl pada lokalno i ne šalji ništa, ili prikaži svaki izveštaj pre nego što bilo šta napusti mašinu.

# cli
settings-doc-cli-ssh_default = Šta otvara "emt ssh": sam CLI, prozor, ili pitanje.
settings-doc-cli-ssh_compat = Koje zastavice "emt ssh" prosleđuje, kao OpenSSH klijent.
settings-doc-cli-ipc_timeout_ms = Koliko dugo CLI poziv čeka odgovor prozora, u milisekundama.
settings-doc-cli-ipc_retries = Koliko puta se IPC poziv ponavlja pre nego što se odbije.
settings-doc-cli-ipc_max_message_bytes = Najveći IPC okvir koji se čita ili piše.
settings-doc-cli-ipc_path = Gde je IPC krajnja tačka; prazno znači podrazumevano.
settings-doc-cli-ipc_dedup_entries = Koliko se IPC odgovora čuva za ponovni pokušaj.
settings-doc-cli-io_chunk_bytes = Koliko bajtova CLI čita i piše u jednom koraku.
settings-doc-cli-resize_poll_ms = Koliko često se na Windowsu proverava veličina terminala.
settings-doc-cli-pager = Da li dugačak izlaz ide kroz pejdžer.
settings-doc-cli-pager_threshold_lines = Iznad ovoga straniči.
settings-doc-cli-exit_codes = Koji skup izlaznih kodova CLI vraća.
settings-doc-cli-history_limit = Koliko redova istorije CLI čita.
settings-doc-cli-completions = Da li se generišu dopune za školu.
settings-doc-cli-open_spawns = Da li "emt open" pokreće prozor kada nijedan ne radi.

# log
settings-doc-log-level = Najniži nivo koji se upisuje u fajl dnevnika.
settings-doc-log-file = Da li se zapisnik piše u fajl.
settings-doc-log-max_files = Koliko fajlova zapisnika se drži pre nego što se najstariji ukloni.
settings-doc-log-max_size_mb = Koliko fajl zapisnika može narasti, u megabajtima, pre nego što se rotira.
settings-doc-log-redact_secrets = Objavljene verzije uvek skrivaju tajne.
settings-doc-log-profile_events = Da li zapisnik bilježi kašnjenje i propusnost svakog prenosa.
settings-doc-log-max_binary_mb = Najveća veličina binarnog fajla komandne linije, u megabajtima.

# Keybindings dialog: the human name of each action (the id stays in keybinds.toml).
keybind-label-quit = Izađi iz programa
keybind-label-close-tab = Zatvori karticu
keybind-label-split-vertical = Podeli vertikalno
keybind-label-split-horizontal = Podeli horizontalno
keybind-label-session-browser = Pregledač sesija
keybind-label-sidebar-toggle = Prikaži ili sakrij bočnu traku
keybind-label-search = Pretraga terminala
keybind-label-broadcast = Slanje unosa u sve panele
keybind-label-parallel = Pokreni na više hostova
keybind-label-tunnels = Tuneli
keybind-label-command-palette = Paleta komandi
keybind-label-new-tab = Nova kartica
keybind-label-next-tab = Sledeća kartica
keybind-label-prev-tab = Prethodna kartica
keybind-label-next-pane = Sledeći panel
keybind-label-prev-pane = Prethodni panel
keybind-label-swap-pane-next = Zameni panel sa sledećim
keybind-label-swap-pane-prev = Zameni panel sa prethodnim
keybind-label-new-window = Nov prozor
keybind-label-detach-pane = Odvoji panel
keybind-label-paste = Nalepi
keybind-label-copy = Kopiraj
keybind-label-copy-mode = Režim kopiranja
keybind-label-select-all = Izaberi sve
keybind-label-select-to-line-start = Izaberi do početka reda
keybind-label-select-to-line-end = Izaberi do kraja reda
keybind-label-clear-scrollback = Obriši istoriju
keybind-label-prev-prompt = Prethodni prompt
keybind-label-next-prompt = Sledeći prompt
keybind-label-rerun = Ponovi poslednju komandu
keybind-label-mark-prompt = Označi prompt
keybind-label-reload-ssh-config = Ponovo učitaj SSH konfiguraciju
keybind-label-quick-connect = Brzo povezivanje
keybind-label-zoom-in = Uvećaj
keybind-label-zoom-out = Umanji
keybind-label-zoom-reset = Vrati veličinu
keybind-label-overlay = Prikaz performansi
keybind-label-help = Pomoć
keybind-label-files-copy = Fajlovi: kopiraj
keybind-label-files-move = Fajlovi: premesti
keybind-label-files-rename = Fajlovi: preimenuj
keybind-label-files-new-folder = Fajlovi: nova fascikla
keybind-label-files-delete = Fajlovi: obriši
keybind-label-files-refresh = Fajlovi: osveži
keybind-label-files-hidden = Fajlovi: prikaži skrivene fajlove
keybind-label-files-select-all = Fajlovi: izaberi sve
keybind-label-files-invert = Fajlovi: obrni izbor
keybind-label-files-filter = Fajlovi: filter
keybind-label-files-path = Fajlovi: idi na putanju
keybind-label-files-parent = Fajlovi: nadređena fascikla
keybind-label-files-sync = Fajlovi: sinhronizuj
keybind-label-files-sort = Fajlovi: sortiraj
keybind-label-files-copy-selection = Fajlovi: kopiraj izbor
keybind-label-files-paste = Fajlovi: nalepi
keybind-label-ai-palette = AI paleta
keybind-label-open-menu-bar = Otvori traku menija
keybind-label-focus-region = Fokus na sledeći deo prozora
keybind-label-focus-region-back = Fokus na prethodni deo prozora

# The crash-report panel: the report is shown, nothing is sent. The title names the
# goal and its subject; `crash.heading` is the body's own first line and says what
# happened, which the title bar does not.
crash.title = Izveštaj o padu
crash.heading = Poslednje pokretanje je palo.
crash.intro = Ovaj izveštaj ostaje na ovom računaru. Ništa se ne šalje; „Sačuvaj kao nacrt“ piše tekst koji možete nalepiti u prijavu greške.
crash.folder = Otvori fasciklu
crash.draft = Sačuvaj kao nacrt…
crash.dismiss = Odbaci
crash.copied = Izveštaj o padu je kopiran.
crash.draft-saved = Nacrt je sačuvan: { $path }
crash.draft-failed = Nacrt nije mogao biti sačuvan: { $why }

# Čitači za `ui.type_scale` i `ui.font_weights`: šta statusna traka kaže kad se vrednost ne može upotrebiti kako je napisana.
ui.type-scale-invalid = ui.type_scale = { $value } traži tri rastuće veličine između { $min } i { $max } pt; koristi se { $used }
ui.font-weights-snapped = ui.font_weights = { $value }: ugrađene su samo debljine 400 i 600; koristi se { $used }

# Korisničke teme (`themes.toml`): zašto tema nije primenjena. Prozor ostaje na prethodnoj temi, a traka kaže koji je par ili ključ pogrešan.
themes.malformed = themes.toml se ne može pročitati ({ $why }); dostupne su samo ugrađene teme
themes.not-a-table = themes.toml: "{ $theme }" mora biti odeljak [{ $theme }] sa linijama uloga = "#rrggbb"; tema nije primenjena
themes.unknown-role = themes.toml: tema "{ $theme }" ima "{ $key }", što nije naziv uloge; tema nije primenjena
themes.bad-value = themes.toml: tema "{ $theme }": "{ $key }" = { $value } nije ispravna vrednost (boje su #rrggbb, scrim-alpha je od 0 do 255); tema nije primenjena
themes.contrast = themes.toml: tema "{ $theme }" nije primenjena: { $fg } na { $bg } je { $got }:1, a potrebno je { $need }:1

# The words a setting's **choices** are shown as in the Settings page.
settings-value-word-auto = Automatski
settings-value-word-on = Uključeno
settings-value-word-off = Isključeno
settings-value-word-none = Nijedno
settings-value-word-always = Uvek
settings-value-word-never = Nikad
settings-value-word-ask = Pitaj
settings-value-word-yes = Da
settings-value-word-no = Ne
settings-value-word-x11 = X11
settings-value-word-wayland = Wayland
settings-value-word-gpu = GPU
settings-value-word-cpu = CPU
settings-value-word-comfortable = Udobno
settings-value-word-compact = Zbijeno
settings-value-word-dense = Gusto
settings-value-word-shift = Shift
settings-value-word-alt = Alt
settings-value-word-ctrl = Ctrl
settings-value-word-visual = Vizuelno
settings-value-word-sound = Zvuk
settings-value-word-both = Oba
settings-value-word-stream = Tok
settings-value-word-block = Blok
settings-value-word-bar = Linija
settings-value-word-underline = Podvlaka
settings-value-word-hollow = Šuplje
settings-value-word-paste = Nalepi
settings-value-word-menu = Kontekstni meni
settings-value-word-copy = Kopiraj
settings-value-word-distinct = Posebne
settings-value-word-all = Sve
settings-value-word-group = Fascikla
settings-value-word-host = Host
settings-value-word-keyring = Sistemski ključenik
settings-value-word-vault = Fajl trezora
settings-value-word-password = Lozinka
settings-value-word-session = Po sesiji
settings-value-word-global = Globalno
settings-value-word-custom = Prilagođeno
settings-value-ssh-host_key_changed-accept-and-log = Prihvati i zapiši
settings-value-word-length = Dužina
settings-value-word-remote-hash = Udaljeni heš
settings-value-word-local = Lokalno
settings-value-word-full = Potpuno
settings-value-word-preview = Pregled
settings-value-word-download = Preuzmi
settings-value-word-name = Ime
settings-value-word-size = Veličina
settings-value-word-date = Datum
settings-value-word-type = Vrsta
settings-value-word-details = Detalji
settings-value-word-list = Lista
settings-value-word-large-icons = Velike ikone
settings-value-word-cwd = Tekuća fascikla
settings-value-word-home = Početna fascikla
settings-value-word-prompt = Pitaj svaki put
settings-value-word-overwrite = Prepiši
settings-value-word-skip = Preskoči
settings-value-word-rename = Preimenuj
settings-value-word-binary = Binarno
settings-value-word-ascii = Tekst (ASCII)
settings-value-word-legacy = Staro
settings-value-word-kitty = Kitty protokol
settings-value-word-click = Na klik
settings-value-word-default = Podrazumevano
settings-value-word-vision = Vid
settings-value-word-auto-safe = Napredno: pitaj, osim za čitanje
settings-value-word-auto-nondestructive = Pitaj samo za rizične komande
settings-value-word-auto-all = Ne pitaj; zabranjene komande odbij
settings-value-word-auto-all-destructive = Napredno: ne pitaj, zanemari zabranjene
settings-value-ai-permission-ask = Pitaj za sve
settings-value-ai-permission-auto = Napredno: pitaj samo za komande
settings-value-word-even = Parno
settings-value-word-odd = Neparno
settings-value-word-raw = Sirovo
settings-value-word-line = Linija
settings-value-word-timestamped = Sa vremenom
settings-value-word-stable = Stabilno
settings-value-word-beta = Beta
settings-value-word-headless = Bez prozora
settings-value-word-gui = Prozor
settings-value-word-standard = Standardno
settings-value-word-switch = Menjaj ekrane
settings-value-word-separate = Odvojeno
settings-value-word-query = Odgovaraj na upite
settings-value-word-set = Dozvoli izmene
settings-value-word-browser = Pregledač sesija
settings-value-word-last = Poslednja kartica
settings-value-word-empty = Prazan prozor
settings-value-word-reuse = Koristi prozor koji radi
settings-value-word-spawn = Otvori novi prozor
settings-value-word-error = Odbij uz grešku
settings-value-word-placeholder = Čekaj Enter
settings-value-word-connect = Poveži se odmah
settings-value-word-fuzzy = Približno
settings-value-word-substring = Podniz
settings-value-word-bookmarks = Samo obeleživači
settings-value-word-bookmarks_config = Obeleživači i SSH konfiguracija
settings-value-word-en = Engleski
settings-value-word-sr-latn = Srpski (latinica)
settings-value-word-unix-shell = Unix ljuska
settings-value-word-cisco = Cisco
settings-value-word-perl = Perl
settings-value-word-sql = SQL
settings-value-word-listen = Slušaj na portu
settings-value-word-classic-dark = Klasična tamna
settings-value-terminal-syntax-standard = Standardno
settings-value-terminal-syntax-none = Bez isticanja
settings-value-ssh-legacy_algorithms-always = Uvek dozvoli
settings-value-ssh-password_policy-always = Uvek sačuvaj
settings-value-ssh-password_policy-ask = Pitaj svaki put
settings-value-ssh-password_policy-never = Nikad ne čuvaj
settings-value-ai-profile-local = Lokalni model
settings-value-transfer-verify-local = Lokalni heš
settings-value-transfer-verify-off = Isključeno
settings-value-update-channel-stable = Stabilno
settings-value-terminal-shell_integration-auto = Automatski
settings-value-ui-language-auto = Prati sistem
settings-value-ui-sidebar_source-bookmarks = Samo obeleživači
settings-value-ui-sidebar_sort-manual = Ručni redosled
settings-value-ui-sidebar_sort-name = Po imenu A–Z
settings-value-ui-sidebar_sort-name-desc = Po imenu Z–A
settings-value-ui-sidebar_sort-host = Po hostu

# The **choices** of the settings the Settings page draws as a select, one row
# each — the same rows the English catalogue has, in this language. The lookup
# chain asks for `settings-value-<key>-<value>` first and the shared
# `settings-value-word-<value>` second, and **every id it asks for is recorded**
# when no catalogue has it: a missing first row would make the window say on
# its status strip that the catalogue is missing a key, even though the second
# row answered it.
settings-value-ai-palette_key-ctrl_alt_i = Ctrl+Alt+I
settings-value-ai-palette_key-ctrl_shift_i = Ctrl+Shift+I
settings-value-general-restore_connect-connect = Poveži se odmah
settings-value-general-restore_connect-placeholder = Čekaj Enter
settings-value-general-single_instance-error = Odbij uz grešku
settings-value-general-single_instance-reuse = Koristi prozor koji radi
settings-value-general-single_instance-spawn = Otvori novi prozor
settings-value-general-start_tab-browser = Pregledač sesija
settings-value-general-start_tab-empty = Prazan prozor
settings-value-general-start_tab-last = Poslednja kartica
settings-value-keyboard-key_protocol-auto = Automatski
settings-value-keyboard-key_protocol-kitty = Kitty protokol
settings-value-keyboard-key_protocol-legacy = Staro
settings-value-log-level-debug = Otklanjanje grešaka
settings-value-log-level-error = Greška
settings-value-log-level-info = Informacije
settings-value-log-level-trace = Praćenje
settings-value-log-level-warn = Upozorenje
settings-value-secrets-backend-auto = Automatski
settings-value-secrets-backend-keyring = Sistemski ključenik
settings-value-secrets-backend-vault = Fajl trezora
settings-value-ssh-forward_agent-ask = Pitaj svaki put
settings-value-ssh-forward_agent-no = Nikad
settings-value-ssh-forward_agent-yes = Uvek
settings-value-ssh-host_key_changed-ask = Pitaj svaki put
settings-value-ssh-key_scope-group = Fascikla
settings-value-ssh-key_scope-host = Host
settings-value-ssh-keygen_type-ecdsa-p256 = ecdsa-p256
settings-value-ssh-keygen_type-ed25519 = ed25519
settings-value-ssh-keygen_type-rsa-4096 = rsa-4096
settings-value-ssh-legacy_algorithms-auto = Pitaj svaki put
settings-value-ssh-legacy_algorithms-off = Nikad
settings-value-telemetry-crash_reports-ask = Pitaj svaki put
settings-value-telemetry-crash_reports-off = Isključeno
settings-value-terminal-alt_screen_mode-separate = Odvojeno
settings-value-terminal-alt_screen_mode-switch = Menjaj ekrane
settings-value-terminal-bell-both = Oba
settings-value-terminal-bell-off = Isključeno
settings-value-terminal-bell-sound = Zvuk
settings-value-terminal-bell-visual = Vizuelno
settings-value-terminal-cursor_style-bar = Linija
settings-value-terminal-cursor_style-block = Blok
settings-value-terminal-cursor_style-hollow = Šuplje
settings-value-terminal-cursor_style-underline = Podvlaka
settings-value-terminal-osc_colors-off = Isključeno
settings-value-terminal-osc_colors-query = Odgovaraj na upite
settings-value-terminal-osc_colors-set = Dozvoli izmene
settings-value-terminal-palette-classic-dark = Klasična tamna
settings-value-terminal-scrollbar-always = Uvek
settings-value-terminal-scrollbar-auto = Automatski
settings-value-terminal-scrollbar-never = Nikad
settings-value-terminal-syntax-cisco = Cisco
settings-value-terminal-syntax-custom-1 = Prilagođeno 1
settings-value-terminal-syntax-custom-2 = Prilagođeno 2
settings-value-terminal-syntax-custom-3 = Prilagođeno 3
settings-value-terminal-syntax-custom-4 = Prilagođeno 4
settings-value-terminal-syntax-custom-5 = Prilagođeno 5
settings-value-terminal-syntax-custom-6 = Prilagođeno 6
settings-value-terminal-syntax-custom-7 = Prilagođeno 7
settings-value-terminal-syntax-custom-8 = Prilagođeno 8
settings-value-terminal-syntax-perl = Perl
settings-value-terminal-syntax-sql = SQL
settings-value-terminal-syntax-unix-shell = Unix ljuska
settings-value-terminal-underlines-all = Sve
settings-value-terminal-underlines-distinct = Posebne
settings-value-terminal-underlines-none = Nijedno
settings-value-ui-dark_title_bar-auto = Automatski
settings-value-ui-dark_title_bar-off = Isključeno
settings-value-ui-dark_title_bar-on = Uključeno
settings-value-ui-density-comfortable = Udobno
settings-value-ui-density-compact = Zbijeno
settings-value-ui-density-dense = Gusto
settings-value-ui-language-en = Engleski
settings-value-ui-language-sr-latn = Srpski (latinica)
settings-value-ui-screen_reader-auto = Automatski
settings-value-ui-screen_reader-off = Isključeno
settings-value-ui-screen_reader-on = Uključeno
settings-value-ui-sidebar_source-bookmarks_config = Obeleživači i SSH konfiguracija
settings-value-ui-theme-dracula = Dracula
settings-value-ui-theme-emuterra-classic = Emuterra klasična
settings-value-ui-theme-emuterra-dark = Emuterra tamna
settings-value-ui-theme-emuterra-light = Emuterra svetla
settings-value-ui-theme-one-dark = One Dark
settings-value-ui-theme-solarized = Solarized
settings-value-update-channel-beta = Beta
status.settings-ok-stays = Stranica ostaje otvorena: jedna vrednost je odbijena, pogledajte crvenu rečenicu ispod nje
status.edit-copies-left = Kopije menjanih datoteka su još ovde ({ $count }): { $path } Ništa nije obrisano.
status.settings-unusable = { $path } se ne može koristiti: { $why } — koriste se ugrađene podrazumevane vrednosti. Čuvanje iz Podešavanja prvo pravi kopiju fajla kao settings.toml.broken-<vreme>.
status.config-set-aside = { $file } je oštećen ({ $why }) — sklonjen je kao { $aside } i koriste se podrazumevane vrednosti.
status.config-unreadable = Konfiguracioni fajl se ne može pročitati: { $why }
empty-states.bookmarks-damaged = { $file } se ne može pročitati: { $why }. Najnovija ispravna rezervna kopija: { $backup }.
empty-states.bookmarks-damaged-no-backup = { $file } se ne može pročitati: { $why }. Nema rezervne kopije koja se može pročitati.
empty-states.action.restore-bookmarks = Vrati iz rezervne kopije
status.bookmarks-restored = Oznake su vraćene iz { $from } — oštećeni fajl je sačuvan kao { $kept }.
status.bookmarks-not-restored = Oznake nisu vraćene: { $why }
status.settings-write-failed = Podešavanja se ne mogu sačuvati: { $dir } nije upisiv
status.settings-broken-kept = Fajl podešavanja je bio oštećen — kopija je sačuvana kao { $kept }.
popup-help-toggle = Prikaži ili sakrij pomoć
popup.steps-disclosure = Šta se dešava, korak po korak
status.no-closed-tab = Nema zatvorene kartice za ponovno otvaranje.
status.no-tabs-to-close = Nema kartica za zatvaranje.
status.closed-tab-unavailable = Ova kartica ne može da se vrati.

# **clap's reči**.
#
# clap piše naslove pomoći i rečenice greške na engleskom i ne dozvoljava da
# se one promene, pa se tekst prevodi posle clap-ovog pisanja. Svaki red je
# jedna od clap-ovih reči; engleski red je reč koju clap koristi.
clap.usage = Upotreba:
clap.options = Opcije:
clap.commands = Komande:
clap.arguments = Argumenti:
clap.error = greška:
clap.try-help = Za više informacija, pokušajte '
clap.tip = savet:
clap.similar-subcommand = slična komanda postoji: '
clap.similar-subcommands = slične komande postoje: '
clap.similar-argument = sličan argument postoji: '
clap.similar-arguments = slični argumenti postoje: '
clap.similar-value = slična vrednost postoji: '
clap.similar-values = slične vrednosti postoje: '
clap.possible-values = moguće vrednosti:
clap.subcommands = komande:
clap.required-arguments = sledeći obavezni argumenti nisu dati:
clap.unrecognized-subcommand = nerazpoznata komanda '
clap.unexpected-argument = neočekivani argument '
clap.found =
clap.invalid-value = neispravna vrednost '
clap.for = ' za '
clap.value-required = vrednost je obavezna za '
clap.none-supplied = ' ali nije data
clap.the-argument = argument '
clap.cannot-be-used-with = ' ne može se koristiti sa
clap.cannot-be-used-twice = ' ne može se koristiti više puta
clap.the-subcommand = komanda '
clap.requires-subcommand = zahteva komandu, ali nije data
clap.equal-sign = jednakost je potrebna kada se vrednost dodeljuje '
clap.unexpected-value = neočekivana vrednost '
clap.no-more-expected = ; više se nije očekivalo
clap.values-required-by = vrednosti zahteva
clap.values-required-for = vrednosti traži
clap.was-provided = je data
clap.were-provided = su data
clap.one-or-more = ili više drugih navedenih argumenata

# **Command line-ove rečenice** — odgovori koje komanda ispiše.
#
# Jedan ključ po rečenici: `cmd.<oblast>.<šta rečenica kaže>`. Engleski red je
# tekst koji komanda ispiše danas, pa engleski izlaz ostaje isti; srpski red
# kaže to na srpskom.
cmd.bookmark.needs-name = oznaka treba ime (ne može biti prazno ili samo razmak)
cmd.bookmark.exists = oznaka `{ $file }` već postoji u { $where }
cmd.bookmark.never-overwrites = `bookmark add` nikada ne prepisuje — obrišite je prvo:
cmd.bookmark.remove-first = emt bookmark rm { $name }
cmd.bookmark.bad-tag = oznake moraju biti 1–32 ASCII slova, brojeva, `.`, `_` ili `-`
cmd.bookmark.saved = oznaka `{ $name }` sačuvana u { $where }
cmd.bookmark.not-found = nema oznake po imenu `{ $name }`
cmd.bookmark.list-hint = ispiši oznake: emt bookmark ls
cmd.bookmark.list-all-hint = ispiši sve oznake: emt bookmark ls
cmd.bookmark.add-hint = dodaj jednu: emt bookmark add --help
cmd.bookmark.restore-hint = vrati najnoviju ispravnu rezervnu kopiju: emt bookmark restore
cmd.bookmark.removed = oznaka `{ $name }` obrisana iz { $where }
cmd.bookmark.moved-out = oznaka `{ $name }` premještena iz svog foldera
cmd.bookmark.moved-to = oznaka `{ $name }` premještena u `{ $folder }`
cmd.bookmark.moved-beside = oznaka `{ $name }` premještena pored `{ $other }`
cmd.bookmark.not-moved = ništa se nije promijenilo: `{ $name }` je već tamo
cmd.bookmark.renamed = oznaka `{ $from }` preimenovana u `{ $to }`
cmd.bookmark.nothing-changed = ništa se nije promijenilo: `{ $from }` već nosi ime `{ $to }`
cmd.bookmark.copied = oznaka `{ $name }` kopirana kao `{ $to }`
cmd.bookmark.nothing-to-change = nema šta promijeniti — navedite bar jedno polje
cmd.bookmark.edit-hint = emt bookmark edit { $name } --group --port --user --note --hostname
cmd.bookmark.bad-port = port 0 nije port
cmd.bookmark.bad-identity-file = putanja do datoteke ključa je prazna
cmd.bookmark.identity-private-used = Koristi se privatni ključ { $name }; .pub datoteka je javna polovina.
cmd.bookmark.identity-is-public = Ovo je javni ključ (.pub). Izaberite datoteku privatnog ključa (isto ime bez .pub).
cmd.bookmark.changed = oznaka `{ $name }` promijenjena u { $where }
cmd.bookmark.restored = { $what } vraćeno iz { $where }
cmd.bookmark.replaced-kept = fajl koji je zamenjen čuva se kao { $where }
cmd.bookmark.none = Nema oznaka u { $where }
cmd.bookmark.count.one = { $count } oznaka iz { $where }
cmd.bookmark.count.few = { $count } oznake iz { $where }
cmd.bookmark.count.many = { $count } oznaka iz { $where }
cmd.completions.off = dopuna u shellu je isključena u podešavanjima
cmd.completions.turn-on = `cli.completions` je false — uključite je sa:
cmd.completions.turn-on-how = emt config set cli.completions true
cmd.config.unknown-setting = nepoznato podešavanje `{ $key }`
cmd.config.list-hint = ispiši sva podešavanja: emt config list
cmd.config.no-path = putanja podešavanja se ne može odrediti
cmd.config.out-of-range = `{ $key }` = { $value } je izvan opsega (dozvoljeno: { $range }) — ništa nije upisano
cmd.config.unknown-section = nepoznata sekcija podešavanja `{ $name }`
cmd.config.sections-are = sekcije su: { $sections }
cmd.config.warning = upozorenje: { $warning }
cmd.config.profile-value = (profil { $name }: ova vrednost je profilova)
cmd.docs.no-such-topic = greška: nema takve teme: { $topic }
cmd.docs.list-hint = pokrenite `emt docs` za listu
cmd.docs.closest = najbliže: { $names }
cmd.history.empty = istorija je prazna
cmd.history.cannot-read = istorija nije mogla da se pročita: { $why }
cmd.folder.exists = folder `{ $name }` već postoji
cmd.folder.not-found = nema takvog foldera `{ $name }`
cmd.folder.list-hint = ispiši ih: emt folder ls
cmd.folder.create-hint = napravite jedan: emt folder add --help
cmd.folder.renamed = folder `{ $from }` preimenovan u `{ $to }`
cmd.folder.moved = folder `{ $name }` premješten u `{ $to }`
cmd.folder.not-moved = ništa se nije promijenilo: folder `{ $name }` je već tamo
cmd.folder.removed = folder `{ $name }` obrisan iz { $where }
cmd.folder.created = folder `{ $name }` napravljen
cmd.folder.none = Nema foldera u { $where }
cmd.folder.count.one = { $count } folder iz { $where }
cmd.folder.count.few = { $count } foldera iz { $where }
cmd.folder.count.many = { $count } foldera iz { $where }
cmd.hosts.none = Nema hostova u { $where }
cmd.hosts.not-readable = proverite da fajl postoji i da se može čitati
cmd.hosts.count.one = { $count } host iz { $where } ({ $files } { $file })
cmd.hosts.count.few = { $count } hosta iz { $where } ({ $files } { $file })
cmd.hosts.count.many = { $count } hostova iz { $where } ({ $files } { $file })
cmd.import.name-them = navedite hostove za uvoz — ispišite ih sa: emt hosts
cmd.import.no-host = nema hosta po imenu `{ $alias }` u ssh konfiguraciji
cmd.import.list-hosts = ispiši dostupne hostove: emt hosts
cmd.import.nothing-to-import = nema šta uvesti: { $what } je već u { $where }
cmd.import.not-a-program = `{ $name }` nije program iz kojeg se uvozi — oni koji jesu: { $names }
cmd.import.already = (već uvezeno)
cmd.import.imported.one = uvezeno: { $count } host u { $where }
cmd.import.imported.few = uvezeno: { $count } hosta u { $where }
cmd.import.imported.many = uvezeno: { $count } hostova u { $where }
cmd.import.no-host-in-file = nema hosta po imenu `{ $alias }` u { $source } fajlu
cmd.import.list-found = ispiši hostove koji su pronađeni: emt import --from { $source } …
cmd.import.found.one = { $count } host pronađen u { $where }
cmd.import.found.few = { $count } hosta pronađena u { $where }
cmd.import.found.many = { $count } hostova pronađeno u { $where }
cmd.import.note = napomena: { $note }
cmd.import.skipped = preskočeno { $name }: { $why }
cmd.import.dry-run = proba: ništa nije upisano
cmd.import.needs-path = Emuterra uvoz treba putanju .emtexport fajla
cmd.import.failed = { $what }: { $why }
cmd.import.imported-more.one = uvezeno: { $hosts } host i { $folders } { $folder } u { $where }
cmd.import.imported-more.few = uvezeno: { $hosts } hostova i { $folders } { $folder } u { $where }
cmd.import.imported-more.many = uvezeno: { $hosts } hostova i { $folders } { $folder } u { $where }
cmd.import.already-imported = već uvezeno: { $names }
cmd.import.saved.one = sačuvana lozinka: { $count }
cmd.import.saved.few = sačuvane lozinke: { $count }
cmd.import.saved.many = sačuvano lozinki: { $count }
cmd.macro.steps = { $name } — koraka: { $count }
cmd.macro.removed = obrisano { $name } (ostalo: { $total })
cmd.macro.imported = uvezeno { $name } u { $where }
cmd.macro.imported-replacing = uvezeno { $name } u { $where }, zamenjujući makro koji je bio tamo
cmd.macro.exported = izvezeno { $name } (koraka: { $count }) u { $where }
cmd.macro.is-fine = { $name } je u redu — koraka: { $count }{ $calls }
cmd.mcp.no-streams = MCP server nije mogao koristiti svoje standardne tokove: { $why }
cmd.mcp.needs-transport = komanda mcp treba prenos: `--stdio` za server, `--url URL` za klijenta
cmd.mcp.no-token = noseći token nije mogao da se pročita; klijent nastavlja bez njega: { $why }
cmd.mcp.bad-params = parametri nisu JSON: { $why }
cmd.serial.port-taken = { $why } — `{ $target }` je zauzet kao port
cmd.serial.detach-hint = pritisnite Enter, pa `~.` da se odvojite
cmd.serial.no-raw = terminal ne može da se prebaci u sirov režim: { $why }
cmd.serial.cannot-read = ne može se čitati { $what }: { $why }
cmd.serial.not-reached = bajtovi nisu stigli do { $name }: { $why }
cmd.serial.written = bajtova: { $count } upisano u { $name }
cmd.serial.opened = { $name } { $what }
cmd.serial.opened-with-profile = { $name } { $what } (profil { $profile })
cmd.serial.no-log = log nije otvoren: { $why }
cmd.serial.log-stopped = log je zaustavljen: { $why }
cmd.show.note = napomena: { $note }
cmd.show.legacy = ⚠ ovaj host traži stare algoritme (SHA-1 / 3des)
cmd.show.weak = { $label }: { $names }
cmd.ssh.record-needs-file = --record treba ime fajla
cmd.ssh.identity-not-remembered = Ključ kojim je prijava uspela nije mogao da se sačuva u bookmark: { $error }
cmd.ssh.short-flags-off = -{ $flags }: kratke zastavice su isključene: `cli.ssh_compat` je false
cmd.ssh.record-failed = fajl snima { $file } nije mogao da se upiše: { $why }
cmd.ssh.forwards-stopped = prosleđivanja su zaustavljena
cmd.syntax.exported = izvezeno { $name } ({ $what }) u { $where }
cmd.syntax.imported = uvezeno { $name } u { $where } ({ $what })
cmd.syntax.imported-replacing = uvezeno { $name } u { $where } ({ $what }), zamenjujući definiciju koja je bila tamo
cmd.tunnel.stopped = tunel `{ $name }` je zaustavljen
cmd.tunnel.up = tunel `{ $name }` je podignut — { $host }:{ $port }
cmd.tunnel.none = nema tunela
cmd.validate.two-configs = data su dva različita konfiguraciona fajla: `{ $one }` kao argument i `{ $two }` preko --ssh-config
cmd.validate.only-one = prosledite samo jedan
cmd.validate.no-config = nema ssh konfiguracije na { $where } — nema šta da se proveri
cmd.validate.missing = { $what } ne postoji
cmd.validate.create-it = napravite ga, ili uputite --ssh-config na postojeći fajl
cmd.validate.problems = { $what } — { $count } { $problem } u { $files } { $file }
cmd.validate.clean = { $what } — { $files } { $file }, { $hosts } { $host }, bez problema
cmd.main.no-json-form = `{ $name }` nema JSON oblik; --json je zanemareno
cmd.main.profile = profil: { $profile }
cmd.main.settings = podešavanja: { $file }
cmd.main.crash-reporter = prijavljivač pada nije mogao da se postavi: { $why }
cmd.main.one-display = jedan prikaz u jednom komadu: --stream, --unified ili --csv
cmd.lib.note = napomena: { $what }
cmd.passphrase.ask = Lozinka za { $what } ({ $where }):
cmd.passphrase.empty = lozinka ne može biti prazna
cmd.did-you-mean = da li ste mislili: { $names }
cmd.table.name = IME
cmd.table.hostname = HOST
cmd.table.port = PORT
cmd.table.user = KORISNIK
cmd.table.group = GRUPA
cmd.table.alias = ALIAS
cmd.table.source = IZVOR
cmd.table.origin = POJATLO
cmd.table.key = KLJUČ
cmd.table.kind = VRSTA
cmd.table.definition = DEFINICIJA
cmd.config.value-with-profile = { $key } = { $value }  (profil: { $profile })
cmd.config.set-under-profile = `config set` upisuje osnovnu vrednost; uredite `[profiles.{ $name }]` ili izostavite `--profile`
settings.applies-restart = Primenjuje se posle ponovnog pokretanja.
settings.applies-new-session = Primenjuje se na nove sesije; otvorene sesije zadržavaju svoje vrednosti.
cmd.import.needs-source-file = uvoz iz { $source } treba putanju fajla koji se čita
cmd.import.nothing-imported = ništa nije uvezeno — navedite hostove za uvoz, ili dajte --all da se uvezu svi: { $count }
cmd.import.no-trust = ova verzija programa Emuterra ne može da čita Emuterra izvoz
cmd.import.no-trust-feature = ova instalacija ga ne sadrži
cmd.import.no-trust-build = instalirajte potpuno izdanje programa Emuterra
cmd.macro.calls = , poziva { $names }
cmd.show.not-supported = { $what } — nije podržano u ovoj verziji
cmd.show.syntax-label = sintaksa
cmd.show.syntax-row = { $syntax }  ({ $source })
cmd.show.syntax-unknown = napomena: `{ $name }` nije definicija koju ova verzija ima; terminal pada na podrazumevanu
cmd.show.kex = kex
cmd.show.host-keys = ključevi hosta
cmd.show.ciphers = šifre
cmd.show.macs = mac
cmd.transfer.no-settings-path = putanja podešavanja se ne može odrediti; dajte --config sa putanjom do settings.toml
cmd.transfer.not-a-level = `{ $name }` nije nivo provere
cmd.transfer.levels-are = nivoi su: { $levels }
cmd.transfer.parallel-zero = `--parallel 0` ne bi premestio ništa
cmd.transfer.parallel-zero-how = broj je najmanje 1
cmd.transfer.need-destination = potreban je fajl ili folder i odredište
cmd.transfer.put-how = emt put LOCAL... HOST:REMOTE
cmd.transfer.get-how = emt get HOST:REMOTE... LOCAL
cmd.transfer.not-a-destination = `{ $name }` nije odredište
cmd.transfer.destination-how = odredište je HOST:REMOTE — na primer web-1:/srv/logs
cmd.transfer.local-unreadable = { $what } nije moglo da se pročita: { $why }
cmd.transfer.remote-is-file = { $what } je fajl, a dato je { $count } stvari
cmd.transfer.remote-is-file-how = navedite folder, ili ih šaljite jedan po jedan
cmd.transfer.local-not-a-directory = { $what } nije folder
cmd.transfer.local-not-a-directory-how = fajlovi se preuzimaju u folder
cmd.transfer.not-a-remote-file = `{ $name }` nije udaljeni fajl
cmd.transfer.remote-file-how = udaljeni fajl je HOST:REMOTE — na primer web-1:/srv/logs/app.log
cmd.transfer.different-hosts = fajlovi su na različitim hostovima
cmd.transfer.different-hosts-how = jedna komanda prenosi fajlove jednog hosta; pokrenite je jednom po hostu
cmd.transfer.server-read-failed = { $what } nije moglo da se pročita na serveru: { $why }
cmd.transfer.no-sftp = SFTP strana nije otvorena
cmd.transfer.no-host = nema hosta po imenu { $name }
cmd.transfer.no-host-how = hostovi su oni iz { $where }
cmd.transfer.journal-note = napomena: dnevnik { $what }: { $why }
cmd.transfer.journal-unreadable = dnevnik { $what } nije mogao da se pročita: { $why }
cmd.tunnel.field.name = ime
cmd.tunnel.field.kind = vrsta
cmd.tunnel.field.host = host
cmd.tunnel.field.bind = vezivanje
cmd.tunnel.field.port = port
cmd.tunnel.field.target = meta
cmd.tunnel.field.source = izvor
cmd.tunnel.field.state = stanje
cmd.history.trim-failed = emuterra: upozorenje: istorija se ne može skratiti: { $error }
cmd.transfer.interrupted = prekinuto — pokrenite istu komandu ponovo ili `emt transfer resume` da nastavite
cmd.tunnel.stop-needs-window = `tunnel stop` treba aktivni prozor
cmd.tunnel.stop-needs-window-how = pokrenite `emt tunnel stop NAME --window`; tunel u prvom planu se zaustavlja sa Ctrl-C
cmd.tunnel.unknown-host = upozorenje: `{ $host }` nije host iz ssh konfiguracije ni oznaka — tunel je sačuvan, ali `tunnel start` neće uspeti dok host ne postoji
cmd.kbdint.pipe-refusal = odgovor se čita sa terminala, a ovo nije terminal
cmd.passphrase.pipe-refusal = lozinka se čita sa terminala, a ovo nije terminal
cmd.pipe.secret-how = tajna na cevi je u onome što je cev napravilo; ako je to ono što želite, kažite --stdin
clap.help-more = Ispiši pomoć (više sa '
clap.help-summary = Ispiši pomoć (sažetak sa '
clap.help-short = Ispiši pomoć
clap.help-subcommand = Ispiši ovu poruku ili pomoć za zadatu komandu
clap.help-subcommand-flag = Ispiši pomoć za komande
clap.version = Ispiši verziju
clap.env = [okolina:
clap.default = [podrazumevano:
cmd.noun.folder.one = folder
cmd.noun.folder.few = foldera
cmd.noun.folder.many = foldera
cmd.noun.file.one = fajl
cmd.noun.file.few = fajla
cmd.noun.file.many = fajlova
cmd.noun.problem.one = problem
cmd.noun.problem.few = problema
cmd.noun.problem.many = problema
cmd.noun.host.one = host
cmd.noun.host.few = hosta
cmd.noun.host.many = hostova
cmd.transfer.moved = { $what } — { $count } { $file } premešteno
cmd.transfer.moved-some = { $what } — { $done } od { $count } { $file } premešteno
cmd.known-hosts.not-built = ova verzija programa Emuterra nema `known-hosts` komandu
cmd.known-hosts.not-built-feature = ova instalacija ga ne sadrži
cmd.known-hosts.not-built-build = instalirajte potpuno izdanje programa Emuterra
cmd.known-hosts.none = Nema ključeva hostova u { $where }
cmd.known-hosts.add-hint = dodajte jedan: emt known-hosts add --help
cmd.known-hosts.count.one = { $count } zapis u { $files } { $file }
cmd.known-hosts.count.few = { $count } zapisa u { $files } { $file }
cmd.known-hosts.count.many = { $count } zapisa u { $files } { $file }
cmd.known-hosts.no-key = nema ključa hosta za { $host }:{ $port } u
cmd.known-hosts.list-hint = ispiši zapisane ključeve: emt known-hosts ls
cmd.known-hosts.removed = obrisan { $where }:{ $line }
cmd.known-hosts.bad-fingerprint = otisak mora biti u obliku `SHA256:…` — onakav kakav ispišuje `ssh-keygen -l` — a ne `{ $fingerprint }`
cmd.known-hosts.fetch-failed = ključ hosta { $host }:{ $port } nije mogao da se dohvati: { $why }
cmd.known-hosts.already = { $host }:{ $port } je već zabeležen sa ovim ključem
cmd.known-hosts.changed = KLJUČ HOSTA SE PROMENIO za { $alias } ({ $host }:{ $port }) — ovo može biti napad
cmd.known-hosts.stored-key = sačuvani ključ  { $old } ({ $file }:{ $line })
cmd.known-hosts.offered-key = ponuđeni ključ { $new }
cmd.known-hosts.nothing-written = ništa nije upisano: dodavanjem bi se verovalo oba ključa; ako je server reinstaliran a novi otisak ste proverili, pokrenite ponovo sa --replace
cmd.known-hosts.added = { $host }:{ $port } dodato u { $file }:{ $line }
cmd.known-hosts.no-store = ovaj profil nema gde da sačuva ključ hosta
cmd.known-hosts.no-store-how = `ssh.store_known_hosts` je isključen, ili je `UserKnownHostsFile` /dev/null
cmd.known-hosts.no-store-name = imenujte fajl sami: emt known-hosts add --file <PATH>
cmd.table.file-line = FAJL:RED
cmd.table.host = HOST
cmd.table.key-type = TIP KLJUČA
cmd.table.fingerprint = OTISAK
cmd.table.marker = OZNAKA

# **Odgovori AI komandi**.
#
# AI komande grade svoj odgovor u `Output` umesto da ga ispišu, a odgovor je
# red oba kataloga: `cmd.ai.<šta odgovor kaže>`. Engleski red je tekst koji
# komanda danas ispisuje.
cmd.ai.check-command-unreadable = fajl { $path } ne može da se pročita: { $error }
cmd.ai.not-built = ova verzija programa Emuterra nema `ai` komandu
cmd.ai.not-built-detail = ova instalacija ga ne sadrži
cmd.ai.not-built-how = instalirajte potpuno izdanje programa Emuterra
cmd.ai.key-empty = AI ključ ne sme biti prazan
cmd.ai.keys.one = { $count } AI ključ u { $where }
cmd.ai.keys.few = { $count } AI ključa u { $where }
cmd.ai.keys.many = { $count } AI ključeva u { $where }
cmd.ai.key-removed = AI ključ za { $reference } uklonjen je iz { $where }
cmd.ai.name-empty = { $what } ne sme biti prazan
cmd.ai.name-dot = { $what } ne sme da drži tačku: to je tačka reference koja odvaja profil od polja
cmd.ai.name-space = { $what } ne sme da drži razmak
cmd.ai.key-in-store = u spremištu tajni
cmd.ai.no-key = nema ključa
cmd.ai.key-not-needed = nije potreban (lokalni profil)
cmd.ai.test.answered = odgovor:  krajnja tačka je odgovorila
cmd.ai.test.answered-model = odgovor:  krajnja tačka je odgovorila ({ $model })
cmd.ai.test.not-asked = odgovor:  nije pitano — nema ključa
cmd.ai.models.listing = modeli:   { $count } — lista same krajnje tačke
cmd.ai.models.not-asked = modeli:   nije pitano — nema ključa
cmd.ai.not-a-prompt = ovo nije AI radnja sa pitanjem
cmd.ai.no-text = nema teksta za slanje
cmd.ai.no-text-hint = daj fajl, cev ili zahtev
cmd.ai.disabled = AI je isključen (ai.enabled = false)
cmd.ai.vision-default-prompt = Opiši ovu sliku.
cmd.ai.file-or-argument = daj fajl kao argument ili sa --file, ne oba
cmd.ai.request-or-argument = daj zahtev kao argument ili sa --file, ne oba
cmd.ai.cannot-read = ne može da se pročita { $path }: { $error }
cmd.ai.cannot-read-stdin = ne može da se pročita standardni ulaz: { $error }
cmd.ai.directory-failed = folder { $path } ne može da se napravi: { $error }
cmd.ai.profile-file-failed = fajl profila ne može da se upiše: { $error }

# **Odgovori SFTP komandi** — lista REPL-a i greške komandi
# (`cmd.sftp.<šta odgovor kaže>`).
cmd.sftp.sudo-with-scp = --sudo traži SFTP: ne može uz --scp
cmd.sftp.sudo-host-is-scp = --sudo traži SFTP, a ovaj host je podešen na SCP (sftp.mode ili njegov pin)
cmd.sftp.sudo-password-question = Lozinka za sudo na { $user }@{ $host }:
cmd.sftp.help-title = komande:
cmd.sftp.ls.about = izlistaj folder — `ls [-a] [-l] [PATH]`
cmd.sftp.cd.about = promeni udaljeni folder — `cd PATH`
cmd.sftp.lcd.about = promeni lokalni folder — `lcd PATH`
cmd.sftp.pwd.about = ispiši udaljeni folder
cmd.sftp.get.about = preuzmi fajl ili folder — `get REMOTE [LOCAL]`
cmd.sftp.put.about = pošalji fajl ili folder — `put LOCAL [REMOTE]`
cmd.sftp.mkdir.about = napravi folder — `mkdir PATH`
cmd.sftp.rm.about = ukloni fajl — `rm [-r --yes] PATH`
cmd.sftp.rm-done = ✓ { $path } (uklonjeno: { $removed })
cmd.sftp.rm-incomplete = { $path }: uklonjeno { $removed }, nije moglo da se ukloni { $failed }:
cmd.sftp.rm-needs-yes = `rm -r` uklanja { $path } i sve u njemu; dodaj `--yes` da bi se izvršilo.
cmd.sftp.rmdir.about = ukloni folder — `rmdir PATH`
cmd.sftp.mv.about = premesti fajl — `mv OLD NEW`
cmd.sftp.cp.about = kopiraj fajlove u folder ili jedan fajl pod novim imenom — `cp SRC… DST`
cmd.sftp.chmod.about = promeni dozvole — `chmod MODE PATH`
cmd.sftp.stat.about = pokaži šta je fajl — `stat PATH`
cmd.sftp.ln.about = napravi simboličku vezu — `ln -s TARGET LINK`
cmd.sftp.readlink.about = ispiši cilj simboličke veze — `readlink PATH`
cmd.sftp.df.about = pokaži slobodan prostor — `df [PATH]`
cmd.sftp.compare.about = označi šta se razlikuje između lokalne i udaljene fascikle — `compare LOCAL REMOTE`
cmd.sftp.compare-usage = upotreba: `compare LOCAL REMOTE`
cmd.sftp.compare-summary = { $different } različitih · { $only } samo na jednoj strani
cmd.sftp.help.about = ispiši ovu listu
cmd.sftp.quit.about = izađi iz REPL-a
cmd.sftp.unknown-command = `{ $command }` nije komanda
cmd.sftp.not-a-directory = { $path } nije folder
cmd.sftp.cannot-send-to-shell = { $path } ne može da se pošalje ljusci
cmd.sftp.needs-argument = `{ $command }` treba { $what }
cmd.sftp.takes-one-argument = `{ $command }` prima samo jedan argument
cmd.sftp.usage-hint = { $command } { $what }
cmd.sftp.mv-needs-two = `mv` treba dva argumenta
cmd.sftp.mv-usage = mv OLD NEW
cmd.sftp.cp-needs-two = `cp` treba izvor i odredište
cmd.sftp.cp-usage = cp SRC… DST
cmd.sftp.nothing-copied = nije moglo ništa da se kopira
cmd.sftp.copied = ✓ { $source } → { $destination } ({ $bytes } bajtova{ $how })
cmd.sftp.copied-with-way = ✓ { $source } → { $destination } ({ $bytes } bajtova, { $how })
cmd.sftp.copied-on-server = kopirano na serveru
cmd.sftp.copied-through-client = kopirano preko ove mašine
cmd.sftp.destination-there = `{ $destination }` je već tu
cmd.sftp.moved = ✓ { $old } → { $new }
cmd.sftp.chmod-needs-two = `chmod` treba režim i putanju
cmd.sftp.chmod-usage = chmod MODE PATH
cmd.sftp.chmod-done = ✓ { $path } — { $mode }
cmd.sftp.ln-symbolic = `ln` pravi simboličku vezu
cmd.sftp.ln-usage = ln -s TARGET LINK
cmd.sftp.ln-done = ✓ { $link } → { $target }
cmd.sftp.get-needs-file = `get` treba fajl ili folder
cmd.sftp.get-usage = get REMOTE [LOCAL]
cmd.sftp.put-needs-file = `put` treba fajl ili folder
cmd.sftp.put-usage = put LOCAL [REMOTE]
cmd.sftp.local-unreadable = { $path } ne može da se pročita: { $error }
cmd.sftp.batch-unreadable = batch fajl { $path } ne može da se pročita: { $error }
cmd.sftp.input-unreadable = ulaz ne može da se pročita: { $error }
cmd.sftp.all-done = ✓ { $command } — svaki fajl je prošao
cmd.sftp.some-failed = ✗ { $command } — { $done } od { $total } fajlova je prošlo
cmd.sftp.file-failed = ✗ { $name } — { $reason }
cmd.sftp.file-cancelled = ✗ { $name } — otkazano
cmd.sftp.scp-needs-sftp = `{ $command }` traži SFTP; ova sesija koristi SCP
cmd.sftp.scp-cp-one-file = preko SCP-a `cp` kopira jedan fajl: cp SRC DST
cmd.sftp.scp-cp-not-folders = preko SCP-a `cp` kopira fajlove, ne foldere

# **Odgovori AI komandi** — oni koje je straža našla.
cmd.ai.no-key-stored = za AI nema sačuvanog ključa
cmd.ai.save-key-hint = sačuvaj jedan sa: emt ai key set <profil> <polje>
cmd.ai.no-key-for = nema ključa za { $reference }
cmd.ai.list-keys-hint = izlistaj AI ključeve: emt ai key ls
cmd.ai.unknown-reference = referenca ključa '{ $reference }' nije neka koju ovaj program poznaje
cmd.ai.reference-shape = referenca je <servis>.<korisnik>, a servisi su: { $services }
cmd.ai.other-namespace = referenca ključa '{ $reference }' imenuje drugi prostor imena ('{ $service }')
cmd.ai.ai-namespace = AI ključ živi u '{ $namespace }'
cmd.ai.unknown-provider = provajder '{ $provider }' nije neki koji ova verzija poznaje
cmd.ai.providers-hint = provajderi su: anthropic, openai
cmd.ai.models.profile = modeli:   { $count } — model koji profil imenuje (ovaj protokol nema listu modela)
cmd.ai.no-api-key = za profil '{ $profile }' nema API ključa
cmd.ai.file-there = fajl već postoji na { $path }
cmd.ai.file-there-hint = nije zamenjen: uredi ga, ili ga ukloni i ponovo pokreni `emt ai init`
cmd.ai.wrote-profile = AI fajl profila je upisan na { $path }
cmd.ai.store-key-hint = stavi ključ u spremište sa: emt ai key set default anthropic

# **Odgovori SFTP komandi** — greške koje je straža našla.
cmd.sftp.ls-option = `{ $option }` nije opcija za `ls`
cmd.sftp.ls-options-hint = opcije su: -a (skriveni), -l (dugo)

# **Odgovori AI komandi** — poslednji nalaz straže.
cmd.ai.key-saved = AI ključ za { $reference } je sačuvan u { $where }
cmd.ai.key-saved-hint = stavi referencu u api_key_ref profila: { $reference }

# **Greške čitača podešavanja**.
cmd.settings.unknown-profile = nema profila `{ $name }`
cmd.settings.no-profiles = profila još nema; dodaj jedan sa `[profiles.{ $name }]`
cmd.settings.profiles-are = profili su: { $profiles }

# **Odgovori komandi za tajne**.
cmd.secret.none = Nema sačuvanih tajni u { $where }
cmd.secret.count.one = { $count } sačuvana tajna u { $where }
cmd.secret.count.few = { $count } sačuvane tajne u { $where }
cmd.secret.count.many = { $count } sačuvanih tajni u { $where }
cmd.secret.not-found = nema sačuvane tajne za { $name }
cmd.secret.list-hint = izlistaj sačuvane tajne: emt secret ls
cmd.secret.removed = sačuvana tajna za { $name } uklonjena je iz { $where }
cmd.secret.needs-store = `secret { $command }` treba izabrano spremište
cmd.secret.password-prompt = Lozinka za { $name }: 
cmd.secret.password-empty = lozinka ne sme biti prazna
cmd.secret.password-saved = lozinka za { $name } sačuvana je u { $where }
cmd.secret.not-built = ova verzija programa Emuterra nema `secret` komandu
cmd.secret.not-built-detail = ova instalacija ga ne sadrži
cmd.secret.not-built-how = instalirajte potpuno izdanje programa Emuterra
cmd.secret.unknown-target = `{ $target }` nije ni sačuvani ključ ni alias u ssh konfiguraciji
cmd.secret.key-shape = ključ izgleda kao `v1/root@192.0.2.82:22`
cmd.secret.unlocked = otključano da
cmd.secret.unlock-note = otključavanje traje samo za ovu komandu
cmd.secret.json-never-carries = JSON oblik komande `secret get` nikad ne nosi vrednost
cmd.secret.json-never-carries-hint = vrednost ide na stdout, obično, i nigde drugde
cmd.secret.needs-reveal = `secret get` ispisuje tajnu, pa treba --reveal
cmd.secret.needs-reveal-hint = vrednost ostaje u spremištu dok ne kažeš tako
cmd.secret.askpass-hint = za program koji pita lozinku koristi `emt askpass`
cmd.secret.printed-warning = upozorenje: tajna se ispisuje na terminal — ostaje u skrolbacku

# **Greške samih jezgra**.
#
# Jezgra ne čitaju katalog: one **imenuju** red i podatke
# (`ConfigError::sentence`, `SecretError::sentence`,
# `ProviderError::sentence`, `TransferError::sentence`), a front end koji
# govori jezik čita red tamo gde prikazuje grešku. Jedan red po **vrsti**
# greške.
fault.config.unknown-key = nepoznato podešavanje `{ $key }` — vidi: emt config list
fault.config.bad-type = { $file }: `{ $key }` mora da bude { $expected }, a dobijeno je { $got }
fault.config.bad-type-no-line = { $file }: red nije dostupan: `{ $key }` mora da bude { $expected }, a dobijeno je { $got }
fault.config.bad-type-line = { $file }:{ $line }: `{ $key }` mora da bude { $expected }, a dobijeno je { $got }
fault.config.bad-value = { $file }: `{ $key }` = `{ $value }` nije dozvoljeno; očekuje se jedno od: { $allowed }
fault.config.bad-grammar = { $file }: `{ $key }` = `{ $value }` je odbijeno — { $reason }
fault.config.parse = ne može da se pročita { $file }: { $error }; ispravi ili ukloni fajl — ništa nije promenjeno
fault.config.unreadable = ne može da se pročita { $file }: { $error }; ništa nije promenjeno — ispravi dozvole i pokušaj opet
fault.config.lock-held = ne može da se zaključa { $file } za pisanje: drugi pisac ga drži (čekao { $waited_ms } ms); pokušaj opet ili podesi general.lock_wait_ms
fault.config.profile-not-found = nema profila `{ $profile }`
fault.config.unknown-alias = nema hosta `{ $alias }` u ssh konfiguraciji — izlistaj ih sa: emt hosts
fault.config.unknown-candidate = nema hosta `{ $alias }` u fajlu koji je pročitan — izlistaj ih sa: emt import --from <program> <path>
fault.config.unknown-preset = nema prezeta `{ $name }` — izlistaj ih sa: emt bookmark preset ls
fault.secrets.unavailable = spremište tajni nije dostupno: { $detail }
fault.secrets.not-found = nema sačuvane tajne
fault.secrets.denied = spremište tajni je odbilo pristup
fault.secrets.backend = greška spremišta tajni: { $detail }
fault.ai.provider.endpoint-refused = krajnja tačka je odbijena: { $reason }
fault.ai.provider.endpoint-refused-named = krajnja tačka { $endpoint } je odbijena: { $reason }
fault.ai.provider.no-key = za ovaj profil nema API ključa
fault.ai.provider.transport = poziv nije uspeo: { $detail }
fault.ai.provider.status = provajder je odgovorio statusom { $status }
fault.ai.provider.status-body = provajder je odgovorio statusom { $status }: { $body }
fault.ai.provider.malformed = odgovor nije kakav je očekivan: { $detail }
fault.ai.provider.malformed-stream = prenos nije kakav je očekivan: { $detail }
fault.ai.provider.stream-error = provajder je prijavio { $kind }: { $message }
fault.transfer.backend = prenos nije mogao da se izvrši: { $detail }
fault.transfer.journal = dnevnik nije mogao da se upiše: { $detail }
fault.transfer.host-key = ključ hosta nije prihvaćen: { $detail }
fault.transfer.auth = prijava je odbijena: { $detail }
fault.transfer.folder-incomplete = nije sve kopirano u { $destination }: { $reason }
fault.transfer.folder-refused = folder nije kopiran u { $destination }: nije bilo moguće izlistati sve fajlove koji su već tamo ({ $reason })

files.offer-heading = Može da se nastavi
files.offer-more = +{ $count } još
files.offer-forgotten = Uklonjeno je prenosa hostova koji više ne postoje: { $count }

transfer-queue.finished-speed = završeno za { $duration } · { $speed }
transfer-queue.under-tenth = manje od 0,1 s
transfer-queue.finished = završeno za { $duration }
transfer-queue.progress-unit = { $done }/{ $total } { $unit }
transfer-queue.verification-sized = potvrđeno { $done }/{ $total } { $unit }
transfer-queue.row-speed-unit = { $speed } { $unit }/s
transfer-queue.throughput-unit = { $speed } { $unit }/s
transfer-queue.file-of = fajl { $index } od { $total }
diagnostics-page.summary-empty = Nema problema u SSH konfiguraciji

sidebar.search-sessions = Pretraži po imenu ili adresi

# Istorija obaveštenja i razumljive poruke o greškama.

# Razlozi zbog kojih je red onemogućen.

# `emt key remote`: the answers of the command.
cmd.key-remote.need-target = navedi host, ili --group sa putem fascikle
cmd.key-remote.need-source = navedi tačno jedno od --key, --vault ili --line
cmd.key-remote.bad-fingerprint = { $value } nije SHA256 otisak (SHA256: i 43 znaka)
cmd.key-remote.group-one-fingerprint = rad nad fasciklom uklanja jedan ključ odjednom: navedi jedan --fingerprint
cmd.key-remote.bad-key-name = { $name } nije ime ključa ove mašine
cmd.key-remote.key-refused = ključ nije prihvaćen: { $why }
cmd.key-remote.unreadable = ne mogu da pročitam { $path }: { $why }
cmd.key-remote.not-a-host = u ssh konfiguraciji nema hosta `{ $host }`; spisak hostova: emt hosts
cmd.key-remote.no-hosts = u fascikli `{ $path }` nema hosta; spisak obeleživača: emt bookmark list
cmd.key-remote.needs-root = --user i --all-users traže vezu kao root
cmd.key-remote.bad-account-name = { $account } nije ispravno ime naloga (mala slova, cifre, _ . -, počinje slovom ili _)
cmd.key-remote.no-such-account = server nema nalog `{ $account }`
cmd.key-remote.host-line = { $host } — povezan kao { $user }
cmd.key-remote.host-error = { $host } — { $error }
cmd.key-remote.account-line = nalog { $account }: ključeva { $count }
cmd.key-remote.read-only-account =   ovaj nalog Emuterra ne može da menja (ime ili početni direktorijum nisu bezbedni)
cmd.key-remote.managed =   njegovi ključevi dolaze iz komande i samo se čitaju: { $command }
cmd.key-remote.no-keys = nema ključeva: ovaj nalog ne prima prijave ključem
cmd.key-remote.unparsed = redova koji nisu razumljivi: { $count } (redovi { $lines }) — ostaju kakvi jesu
cmd.key-remote.permission = upozorenje: { $path } je upisiv za druge ili pripada nekom drugom; sshd sa StrictModes ga preskače
cmd.key-remote.more-accounts = još naloga koji nisu prikazani: { $count }
cmd.key-remote.no-comment = bez komentara
cmd.key-remote.ca = CA (veruje sertifikatima)
cmd.key-remote.flag-dsa = slab ključ: DSA
cmd.key-remote.flag-rsa-short = slab ključ: RSA { $bits }
cmd.key-remote.flag-ecdsa-p256 = ECDSA P-256
cmd.key-remote.flag-expired = istekao
cmd.key-remote.session-key = ključ ove sesije
cmd.key-remote.your-key = tvoj ključ: { $name }
cmd.key-remote.unknown-key = nepoznat: nije ključ ove mašine
cmd.key-remote.added = dodat { $fingerprint } na { $account }@{ $host } ({ $path })
cmd.key-remote.removed = uklonjen { $fingerprint } sa { $account }@{ $host } ({ $path })
cmd.key-remote.dry-add = probni rad: dodao bi { $fingerprint } na { $account }@{ $host } ({ $path })
cmd.key-remote.dry-remove = probni rad: uklonio bi { $fingerprint } sa { $account }@{ $host } ({ $path })
cmd.key-remote.backup = rezervna kopija na serveru: { $path }
cmd.key-remote.warn-other-account = upozorenje: nalogu { $account } ne ostaje nijedan ključ i možda koristi lozinku
cmd.key-remote.warning-last-key = poslednji ključ ovog naloga
cmd.key-remote.outcome-will-add = biće dodat
cmd.key-remote.outcome-will-remove = biće uklonjen
cmd.key-remote.outcome-already-present = već postoji
cmd.key-remote.outcome-not-present = ne postoji
cmd.key-remote.outcome-skipped-would-lock-out = preskočeno: zaključao bi pristup ({ $detail })
cmd.key-remote.outcome-unreachable = nedostupan ({ $detail })
cmd.key-remote.outcome-failed = nije uspelo ({ $detail })
cmd.key-remote.outcome-added = dodat
cmd.key-remote.outcome-removed = uklonjen
cmd.key-remote.outcome-skipped-changed = preskočeno: datoteka se promenila posle pregleda
cmd.key-remote.outcome-no-such-account = preskočeno: nema takvog naloga
cmd.key-remote.outcome-needs-root = preskočeno: potrebna je veza kao root
cmd.key-remote.outcome-skipped-identity = preskočeno: veza ili nalog su se promenili posle pregleda

# Server keys dialog
context.remote-keys = Ključe&vi servera…
context.remote-keys-folder = Ključe&vi servera za ovaj folder…
remote-keys.unavailable = Ključevi servera nisu dostupni u ovom prozoru
remote-keys.title = Ključevi koje prihvata { $host }
remote-keys.account = Nalog
remote-keys.account-option = { $name } — ključeva: { $keys }
remote-keys.connected-as = Povezan kao { $user }.
remote-keys.connected-as-root = Povezan kao { $user } · naloga: { $count }.
remote-keys.col-type = Vrsta
remote-keys.col-fingerprint = Otisak
remote-keys.col-comment = Komentar
remote-keys.col-status = Stanje
remote-keys.options-line = Opcije: { $options }
remote-keys.no-comment = bez komentara
remote-keys.loading = Čitam ključeve servera { $host }…
remote-keys.empty = Nema ključeva — ovaj nalog ne prihvata prijavu ključem
remote-keys.empty-unreadable = Ključevi ovog naloga nisu mogli da se pročitaju — greška je ispod
remote-keys.select-to-remove = Izaberite ključ da biste ga uklonili.
remote-keys.selected-one = Izabran je { $count } ključ
remote-keys.selected-few = Izabrana su { $count } ključa
remote-keys.selected-many = Izabrano je { $count } ključeva
remote-keys.add = Dodaj ključ…
remote-keys.remove-selected = Ukloni izabrano
remote-keys.close = Zatvori
remote-keys.retry = Pokušaj ponovo
remote-keys.badge-weak = slab ključ
remote-keys.badge-weak-accessible = slab ključ: { $type }
remote-keys.badge-ecdsa = ECDSA P-256
remote-keys.badge-ecdsa-accessible = ECDSA P-256 ključ
remote-keys.badge-expired = istekao
remote-keys.badge-expired-accessible = istekao ključ
remote-keys.badge-ca = CA (veruje sertifikatima)
remote-keys.badge-ca-accessible = sertifikaciono telo: veruje sertifikatima koje potpiše
remote-keys.badge-session = ključ ove sesije
remote-keys.badge-session-accessible = ključ kojim je ova sesija prijavljena
remote-keys.badge-session-maybe = možda ključ ove sesije
remote-keys.badge-session-maybe-accessible = moguće ključ kojim je ova sesija prijavljena
remote-keys.badge-in-vault = vaš ključ: { $name }
remote-keys.badge-in-vault-accessible = ključ ovog računara: { $name }
remote-keys.badge-unknown = nije vaš ključ
remote-keys.badge-unknown-accessible = server ga prihvata, ali nije jedan od vaših ključeva
remote-keys.managed-by = Ključeve ovog naloga daje komanda i oni su samo za čitanje: { $command }
remote-keys.read-only-account = Emuterra ne može menjati ovaj nalog (ime ili home nisu bezbedni).
remote-keys.file-error = Ključevi se nisu mogli pročitati: { $error }
remote-keys.unparsed = Redova koji nisu razumljivi: { $count } (redovi { $lines }) — ostaju kakvi jesu
remote-keys.permissions = { $path } mogu da menjaju drugi ili pripada nekom drugom; sshd sa StrictModes ga ignoriše
remote-keys.more-accounts = Još naloga koji nisu prikazani: { $count }
remote-keys.add-title = Dodavanje ključa nalogu { $account }@{ $host }
remote-keys.add-loading = Čitam ključeve naloga { $account }…
remote-keys.add-source = Ključ
remote-keys.add-source-paste = Nalepi javni ključ…
remote-keys.add-needs-key = Izaberite ili nalepite javni ključ.
remote-keys.add-paste = Javni ključ
remote-keys.add-paste-help = Jedan red: ssh-ed25519 AAAA… komentar. Privatni ključ se nikad ne prihvata.
remote-keys.add-browse = Pretraži…
remote-keys.add-clipboard = Nalepi ključ
remote-keys.add-clipboard-no-key = U clipboard-u nema javnog ključa. Kopirajte red ssh-ed25519 AAAA… i pokušajte ponovo.
remote-keys.add-filter-pub = Datoteke javnih ključeva (.pub)
remote-keys.add-filter-all = Svi fajlovi
remote-keys.add-file-unreadable = Fajl nije mogao da se pročita: { $error }
remote-keys.add-file-too-large = Ovaj fajl je prevelik da bi bio javni ključ.
remote-keys.add-advanced = Napredno: ograniči ovaj ključ…
remote-keys.add-done = Gotovo
remote-keys.add-advanced-title = Ograničavanje ključa
remote-keys.add-examples = Šta koji izbor radi, sa primerima
remote-keys.add-advanced-help = Ograničava šta ključ sme da radi na serveru. Ostavite sve prazno za običan ključ koji sme sve.
remote-keys.add-from = Samo sa ovih adresa
remote-keys.add-from-help = Odvojeno zarezom; ! isključuje. Primer: 192.0.2.10, 198.51.100.0/24. Ključ se odbija sa svake druge adrese.
remote-keys.add-restrict = Ograniči sve
remote-keys.add-restrict-help = Isključuje terminal, tunele, agenta i X11 odjednom; zatim ispod vratite samo ono što ključ treba.
remote-keys.add-command = Pokreni samo ovu komandu
remote-keys.add-command-help = Ključ ne može da pokrene ništa drugo. Primer: /usr/local/bin/backup.sh
remote-keys.add-expires = Ističe
remote-keys.add-expires-help = Dan kada server prestaje da prihvata ključ, kao GGGGMMDD. Primer: 20270131
remote-keys.add-restrict-implied = Terminal, tuneli i prosleđivanje agenta / X11 su već isključeni zbog „Ograniči sve“.
remote-keys.add-no-pty-help = (no-pty) Za ključeve koji samo pokreću komande ili prenose fajlove: ne dobija interaktivni terminal.
remote-keys.add-no-forwarding-help = Ključ ne može da otvara tunele kroz server (no-port-forwarding).
remote-keys.add-no-agent = Bez prosleđivanja agenta / X11
remote-keys.add-no-agent-help = Ključ ne može da prosleđuje vaš agent ni X11 prozore (no-agent-forwarding, no-X11-forwarding).
remote-keys.add-preview = Upisuje se ispred ključa: { $options }
remote-keys.add-preview-none = Upisuje se ispred ključa: ništa
remote-keys.add-from-invalid = Adrese nisu ispravne: koristite imena, adrese ili obrasce razdvojene zarezima, sa ! ispred onoga što se isključuje.
remote-keys.add-command-invalid = Komanda ne sme da sadrži dvostruki navodnik, kosu crtu unazad ni kontrolni znak.
remote-keys.add-expiry-invalid = Datum mora biti GGGGMMDD, na primer 20270131.
remote-keys.add-no-pty = Bez terminala
remote-keys.add-no-forwarding = Bez tunela
remote-keys.legend-weak = Slab ključ: star ili kratak ključ koji može da se razbije; zamenite ga ED25519 ključem.
remote-keys.legend-ecdsa = ECDSA P-256: prihvaćen, ali se ED25519 preporučuje.
remote-keys.legend-expired = Istekao: vreme isteka ključa je prošlo, pa ga server više ne prihvata.
remote-keys.legend-ca = CA (veruje sertifikatima): ovaj red veruje svakom sertifikatu koji potpiše ovaj autoritet, a ne jednom ključu.
remote-keys.legend-session = Ključ ove sesije: ključ kojim je ova veza prijavljena. Uklanjanje traži oprez.
remote-keys.legend-in-vault = Vaš ključ: ključ ovog računara (u vašem ~/.ssh ili trezoru), prikazan sa imenom.
remote-keys.legend-unknown = Nije vaš ključ: server ga prihvata, ali nije jedan od vaših ključeva (nema odgovarajućeg javnog ključa u vašem ~/.ssh ili trezoru), pa je tuđ ključ ili ključ za isporuku.
remote-keys.add-options = Sirove opcije
remote-keys.add-options-help = Za stručnjake: upisuju se ispred ključa onako kako su ukucane, na primer command="/bin/true".
remote-keys.add-ready = Spreman za dodavanje: { $fingerprint }
remote-keys.add-already = Već je prihvaćen: { $fingerprint }
remote-keys.add-private-key = Ovo je privatni ključ. Prihvata se samo javni ključ (ssh-ed25519 AAAA…).
remote-keys.add-multiple-lines = Unesite jedan red javnog ključa.
remote-keys.add-too-long = Red ključa je predug.
remote-keys.add-not-a-key = Ovo nije OpenSSH javni ključ.
remote-keys.add-button = Dodaj
remote-keys.confirm-title-one = Ukloniti { $count } ključ sa naloga { $account }@{ $host }?
remote-keys.confirm-title-few = Ukloniti { $count } ključa sa naloga { $account }@{ $host }?
remote-keys.confirm-title-many = Ukloniti { $count } ključeva sa naloga { $account }@{ $host }?
remote-keys.confirm-line = { $type }  { $fingerprint }  { $comment }
remote-keys.confirm-more = i još { $count }.
remote-keys.confirm-remove = Ukloni
remote-keys.confirm-other-way = Imam drugi način da se prijavim
remote-keys.warn-session-key = Ovo je ključ kojim ste povezani. Prvo se pravi druga veza drugim vašim ključem; ako ne uspe, ništa se ne uklanja.
remote-keys.warn-last-key = Ovo je poslednji ključ naloga kojim ste povezani. Označite polje ispod samo ako se možete prijaviti na drugi način.
remote-keys.warn-other-account = Nalog { $account } neće imati nijedan ključ i možda koristi lozinku.
remote-keys.warn-duplicates = Uklanja se i još redova sa istim ključem: { $count }.
remote-keys.result-added = Dodat { $fingerprint } nalogu { $account }@{ $host }
remote-keys.result-removed = Uklonjen { $fingerprint } sa naloga { $account }@{ $host }
remote-keys.result-would-add = Dodao bi { $fingerprint } nalogu { $account }@{ $host }
remote-keys.result-would-remove = Uklonio bi { $fingerprint } sa naloga { $account }@{ $host }
remote-keys.result-backup = Rezervna kopija na serveru: { $path }
remote-keys.error-connect = Server nije dostupan (korak { $step }). { $detail }
remote-keys.error-server = Server nije uradio ono što je traženo (korak { $step }). { $detail }
remote-keys.error-changed = Datoteka se promenila na serveru otkako ste je otvorili, pa ništa nije upisano (korak { $step }). Spisak je osvežen.
remote-keys.error-verify = Upisana datoteka nije pročitana kako je planirano (korak { $step }).
remote-keys.refused-not-root = Samo root može menjati ključeve drugog naloga.
remote-keys.refused-account-name = Ovaj nalog se ne može bezbedno menjati.
remote-keys.refused-outside-home = Datoteka je van home foldera naloga i treba root.
remote-keys.refused-symlink = Datoteka ili njen folder je simbolička veza; ne zamenjuje se.
remote-keys.refused-too-large = Datoteka je veća od ograničenja.
remote-keys.refused-managed = Ključeve daje komanda i oni su samo za čitanje.
remote-keys.refused-unsafe = Putanja sadrži znakove koji se ne mogu bezbedno proslediti.
remote-keys.refused-plan = Planirana izmena nije prošla sopstvenu proveru; ništa nije upisano.
remote-keys.lockout-last-key = Odbijeno: ovim bi se uklonio poslednji ključ naloga kojim ste povezani. Potvrdite da imate drugi način ulaska.
remote-keys.lockout-session-key = Odbijeno: ovo je ključ kojim ste povezani i nijedan drugi vaš ključ ne bi radio.
remote-keys.lockout-second = Odbijeno: druga veza ključem koji ostaje nije uspela. { $detail }
remote-keys.edit-already = Ovaj ključ je već prihvaćen.
remote-keys.edit-missing = Izabrani ključ više nije u datoteci.
remote-keys.state-unchanged = Datoteka na serveru je nepromenjena.
remote-keys.state-changed-verified = Datoteka na serveru je izmenjena i proverena.
remote-keys.state-restored = Datoteka na serveru je vraćena iz rezervne kopije.
remote-keys.state-not-restored = Datoteka na serveru je možda izmenjena i nije se mogla vratiti; rezervna kopija je na serveru.
remote-keys.state-unknown = Stanje datoteke na serveru nije poznato; proverite ga pre novog pokušaja.
remote-keys.folder-hint = Prvo pregled: ništa se ne upisuje dok ne pokrenete plan.
remote-keys.folder-needs-operation = Izaberite ključ ili unesite otisak radi pregleda.
remote-keys.folder-nothing-to-run = Nema šta da se pokrene: nijedan host se neće promeniti.
remote-keys.folder-operation = Radnja
remote-keys.folder-op-add = Dodaj ključ na svaki server
remote-keys.folder-op-remove = Ukloni ključ sa svakog servera
remote-keys.folder-key = Ključ za dodavanje
remote-keys.folder-fingerprint = Otisak za uklanjanje
remote-keys.folder-fingerprint-help = SHA256: i 43 znaka, kako ga prikazuje dijalog jednog servera.
remote-keys.folder-col-host = Server
remote-keys.folder-col-account = Nalog
remote-keys.folder-col-result = Ishod
remote-keys.folder-preview = Pregled
remote-keys.folder-run = Pokreni
remote-keys.folder-previewing = Čitam servere…
remote-keys.folder-running = Izvršava se…
remote-keys.folder-no-hosts = U ovom folderu nema servera.
remote-keys.folder-summary = Izmenjeno servera: { $done } od { $total } · neuspelo: { $failed } · preskočeno: { $skipped }
remote-keys.folder-account = Nalog
remote-keys.folder-account-connected = Nalog sa kojim se svaki server povezuje
remote-keys.folder-account-another = Drugi nalog
remote-keys.folder-account-name = Ime naloga
remote-keys.folder-account-invalid = Unesi ispravno ime naloga: mala slova, cifre, _ . - (počinje slovom ili _).
remote-keys.outcome-will-add = dodaće se
remote-keys.outcome-will-remove = ukloniće se
remote-keys.outcome-already-present = već postoji
remote-keys.outcome-not-present = ne postoji
remote-keys.outcome-would-lock-out = preskočeno: zaključalo bi ({ $detail })
remote-keys.outcome-unreachable = nedostupan ({ $detail })
remote-keys.outcome-failed = neuspelo ({ $detail })
remote-keys.outcome-added = dodat
remote-keys.outcome-removed = uklonjen
remote-keys.outcome-skipped-changed = preskočeno: datoteka se promenila posle pregleda
remote-keys.outcome-no-such-account = preskočeno: nema takvog naloga
remote-keys.outcome-needs-root = preskočeno: potrebna je veza kao root
remote-keys.outcome-skipped-identity = preskočeno: veza ili nalog su se promenili posle pregleda
remote-keys.outcome-last-key-warning = poslednji ključ ovog naloga
error.copy-details = Kopiraj detalje

# **Blok stanja** pregledača fajlova: lista koja nije mogla da se pročita, sa uzrokom, lekom i
# sirovim detaljima (redizajn Fajlova, prvi deo).
state-block.title-denied = Ne mogu da otvorim { $path }
state-block.title-unreachable = Ne mogu da dosegnem { $host }
state-block.title-not-sftp = { $host } ovde ne nudi SFTP
state-block.title-other = Ne mogu da pročitam { $path }
state-block.remedy-denied = Zatražite pristup od administratora ili otvorite fasciklu koju smete da čitate.
state-block.remedy-unreachable = Proverite mrežu i server, pa pokušajte ponovo.
state-block.remedy-not-sftp = Zamolite administratora da uključi SFTP podsistem ili koristite SCP za ovaj host.
state-block.remedy-other = Pokušajte ponovo. Ako i dalje ne uspeva, kopirajte detalje za podršku.
state-block.retry = Pokušaj ponovo
state-block.details = Detalji
state-block.hide-details = Sakrij detalje
state-block.copy = Kopiraj detalje
state-block.cancel = Otkaži
state-block.still-waiting = Još čekam { $host }
state-block.this-server = server
state-block.details-path = Putanja: { $path }
state-block.details-host = Host: { $host }
state-block.copied = Detalji su kopirani.
sftp-pane.cancelled = Listanje je otkazano.

# The transfer conflict dialog (Files redesign, part 6).
conflict-dialog.title = „{ $name }“ već postoji
passphrase-dialog.file-label = Fajl ključa
vault-dialog.file-label = Fajl trezora
agent-forward.key-label = Fajl ključa
conflict-dialog.existing-label = U odredištu
conflict-dialog.incoming-label = Stiže
preset-dialog.taken-label = Zauzeta imena
conflict-dialog.apply-all = Primeni na svih { $count } preostalih
conflict-dialog.keep-both = Zadrži oba
conflict-dialog.replace = Zameni
conflict-dialog.skip = Preskoči

# The transfer dock's row buttons (Files redesign, part 5).
transfer-queue.details = Detalji
transfer-queue.clear-done = Obriši završene
transfer-queue.details-copied = { $name }: razlog je kopiran

# The Commander keys of the Files page (Files redesign, part 7).
settings-label-sftp-page_new_folder_key = Taster za novu fasciklu (stranica Datoteke)
settings-doc-sftp-page_new_folder_key = Kombinacija koja pravi novu fasciklu u fokusiranom oknu stranice Datoteke (Commander).
settings-label-sftp-page_delete_key = Taster za brisanje (stranica Datoteke)
settings-doc-sftp-page_delete_key = Kombinacija koja briše izbor u fokusiranom oknu stranice Datoteke (Commander).
settings-label-sftp-select_next_key = Taster za izbor i pomak naniže
settings-doc-sftp-select_next_key = Kombinacija koja bira stavku pod kursorom i pomera se naniže.
keybind-label-files-page-new-folder = Fajlovi: nova fascikla (stranica)
keybind-label-files-page-delete = Fajlovi: obriši (stranica)
keybind-label-files-select-next = Fajlovi: izaberi i pomeri naniže
settings-label-sftp-download_key = Taster za preuzimanje
settings-doc-sftp-download_key = Kombinacija koja preuzima izbor.
settings-label-sftp-upload_key = Taster za otpremanje
settings-doc-sftp-upload_key = Kombinacija koja otprema fajlove u tekuću fasciklu.
settings-label-sftp-new_file_key = Taster za novi fajl
settings-doc-sftp-new_file_key = Kombinacija koja pravi novi prazan fajl u tekućoj fascikli.
settings-label-sftp-copy_path_key = Taster za kopiranje putanje
settings-doc-sftp-copy_path_key = Kombinacija koja kopira pune putanje izbora (fasciklu kad ništa nije izabrano).
settings-label-sftp-path_to_terminal_key = Taster za putanju u terminal
settings-doc-sftp-path_to_terminal_key = Kombinacija koja ukucava putanje izbora pod navodnicima u terminal, bez Entera.
settings-label-sftp-path_menu_key = Taster za listu putanja
settings-doc-sftp-path_menu_key = Kombinacija koja otvara listu polja za putanju.
settings-label-sftp-path_history = Zapamćene fascikle po hostu
settings-doc-sftp-path_history = Koliko posećenih fascikli polje za putanju pamti po hostu (0 = nijednu).
settings-label-sftp-columns_sidebar = Kolone bočne trake
settings-doc-sftp-columns_sidebar = Kolone koje prikazuje pregledač u bočnoj traci, redom: name, size, modified, permissions, owner, type.
settings-label-sftp-columns_page = Kolone stranice Fajlovi
settings-doc-sftp-columns_page = Kolone koje prikazuju oba okna stranice Fajlovi, redom: name, size, modified, type.
settings-label-sftp-confirm_transfer = Potvrda prenosa
settings-doc-sftp-confirm_transfer = Pitaj gde ide preuzimanje, otpremanje ili premeštanje, i sa kojim podešavanjima, pre nego što počne.
settings-label-sftp-transfer_background = Prenos u pozadini
settings-doc-sftp-transfer_background = Potvrđeni prenos radi u redu u pozadini, a ti nastavljaš da radiš.
settings-label-transfer-speed_limit_kib = Ograničenje brzine prenosa (KiB/s)
settings-doc-transfer-speed_limit_kib = Gornja granica bajtova koje red prenosa pomera, u KiB u sekundi; 0 znači bez ograničenja.
settings-label-transfer-when_done = Kada red završi
settings-doc-transfer-when_done = Šta se desi kada red prenosa završi: ništa, zatvori sesiju ili prikaži obaveštenje.
keybind-label-files-download = Fajlovi: preuzmi
keybind-label-files-upload = Fajlovi: otpremi
keybind-label-files-new-file = Fajlovi: novi fajl
keybind-label-files-copy-path = Fajlovi: kopiraj putanju
keybind-label-files-path-to-terminal = Fajlovi: putanja u terminal
keybind-label-files-path-menu = Fajlovi: lista putanja

# The SFTP sidebar header's state word (Files redesign, defect 22).
sftp-header.connected = Povezano
sftp-header.loading = Učitavanje
sftp-header.failed = Greška
transfer-queue.restart = Pokreni ponovo
transfer-queue.remove = Ukloni
transfer-queue.cannot-pause = { $name }: ne radi, pa se ne može pauzirati
transfer-queue.cannot-resume = { $name }: samo pauziran prenos može da se nastavi
transfer-queue.nothing-to-do = Nema šta da se uradi za izabrani prenos
transfer-queue.hint-pause = nijedan prenos u toku nije izabran
transfer-queue.hint-resume = nijedan pauziran prenos nije izabran
transfer-queue.hint-cancel = nijedan nezavršen prenos nije izabran
transfer-queue.hint-cancel-all = ništa nije u toku niti čeka

# dialog-windows: lane A
settings-label-ui-dialog_windows = Prozori dijaloga
settings-doc-ui-dialog_windows = Gde se prikazuju dijalozi i paneli: "auto" otvara poseban prozor na Windowsu i X11 a na Waylandu drži list unutar prozora, "windows" uvek otvara prozor, "in_window" uvek drži list unutar prozora.
settings-value-ui-dialog_windows-auto = Automatski
settings-value-ui-dialog_windows-windows = Poseban prozor
settings-value-ui-dialog_windows-in_window = Unutar prozora

# dialog-windows: lane C2
session-sheet.tab-note = Beleška
session-sheet.group-note = Beleška o ovom hostu
session-sheet.section-connection = Veza
session-sheet.value-not-set = Nije postavljeno
session-sheet.import-to-edit = Uvezi radi izmene
session-sheet.section-sign-in = Prijava
session-sheet.section-organization = Organizacija
session-sheet.section-options = Opcije veze
session-sheet.section-terminal = Terminal
session-sheet.section-shortcuts = Prečice
session-sheet.keys-explanation = Prečice su iste za svaki host, pa se menjaju na jednom mestu, u „Prečice tastature“.
session-sheet.legacy-title = Stari algoritmi
session-sheet.legacy-on = Uključeno
session-sheet.legacy-off = Isključeno
session-sheet.legacy-help = Dozvoljava starije algoritme za razmenu ključeva, šifrovanje i ključ hosta, za uređaj koji ne podržava aktuelne. Uključi samo za taj host.
session-sheet.note-help = Slobodan tekst za vas. Prikazuje se kao opis uz host i nikad se ne šalje serveru.
session-sheet.note-needs-bookmark = Ovaj host postoji samo u SSH konfiguraciji, pa nema belešku. Uvezite ga da biste je dodali.
session-sheet.unsaved.one = { $count } izmena nije sačuvana
session-sheet.unsaved.few = { $count } izmene nisu sačuvane
session-sheet.unsaved.many = { $count } izmena nije sačuvano
# dialog-windows: lane C3
remote-keys.title-folder-goal = Dodavanje ili uklanjanje ključa na svakom serveru
remote-keys.folder-step-key = Ključ
remote-keys.folder-step-review = Pregled servera
remote-keys.folder-step-result = Ishod
remote-keys.folder-section-key = Koji ključ
remote-keys.folder-back = Nazad
remote-keys.folder-findings = Neki serveri traže pažnju. Ostaju kakvi jesu kad pokrenete plan.
remote-keys.folder-run-add-one = Dodaj na { $count } server
remote-keys.folder-run-add-few = Dodaj na { $count } servera
remote-keys.folder-run-add-many = Dodaj na { $count } servera
remote-keys.folder-run-remove-one = Ukloni sa { $count } servera
remote-keys.folder-run-remove-few = Ukloni sa { $count } servera
remote-keys.folder-run-remove-many = Ukloni sa { $count } servera
remote-keys.folder-status-one = { $hosts } server u { $folder } · promeniće se { $changes }
remote-keys.folder-status-few = { $hosts } servera u { $folder } · promeniće se { $changes }
remote-keys.folder-status-many = { $hosts } servera u { $folder } · promeniće se { $changes }
remote-keys.folder-status-warning-one = · { $count } server bez ijednog ključa
remote-keys.folder-status-warning-few = · { $count } servera bez ijednog ključa
remote-keys.folder-status-warning-many = · { $count } servera bez ijednog ključa
rotate-dialog.steps-title = Šta se dešava, korak po korak
rotate-dialog.steps-summary = 4 koraka
rotate-dialog.steps-progress = { $done } od { $total } urađeno
key-batch-dialog.footer-status = Gotovo: { $done } od { $total }
parallel-dialog.footer-hosts = Serveri: { $count }
host-picker.footer-status = Izabrano: { $ticked } od { $total }
host-picker.tick-to-use = Označite bar jedan server.
mcp-activity.footer-status = Pozivi: { $count }
licences.count-label = Uključeno
import-dialog.footer-status = Izabrano: { $ticked } od { $total }
import-dialog.tick-to-import = Označite servere za uvoz.
# dialog-windows: lane C1
host-key.trust-title = Verujete li ovom hostu?
host-key.changed-goal-title = Verujete li izmenjenom ključu hosta?
host-key.accept-and-save = Prihvati i sačuvaj
host-key.accept-once = Prihvati samo sada
host-key.reject = Odbij
host-key.details-title = Detalji
host-key.nothing-saved = Ništa neće biti sačuvano: za ovaj host nema upisive datoteke known_hosts.
tree-menu.move-action = Premesti
drop.folder.upload = Otpremi
host-key.strict-name = StrictHostKeyChecking je podešeno na { $policy }.

# dialog-windows: lane C2, editors
connect-dialog.advanced-title = Napredne opcije
connect-dialog.advanced-defaults = Podrazumevano
connect-dialog.advanced-jump = preko { $host }
connect-dialog.advanced-legacy = stari algoritmi uključeni
tunnel-form.section-tunnel = Tunel
tunnel-form.section-local = Ovaj računar
tunnel-form.section-target = Odredište
macro-steps.section-step = Izabrani korak
macro-steps.add-step = Dodaj korak…
macro-steps.kind-choose = Izaberi…
macro-steps.kind-text = Tekst
macro-steps.kind-key = Taster
macro-steps.kind-paste = Umetak
macro-steps.kind-wait = Čekanje
macro-steps.kind-wait-for = Čekanje na tekst
macro-steps.kind-call = Poziv makra
macro-steps.kind-folder = Fascikla
macro-steps.kind-mouse = Miš
macro-steps.kind-paused = Pauzirano
host-details-dialog.store-vault = šifrovani fajl trezora
host-details-dialog.store-keychain = sistemski ključenik
host-details-dialog.store-memory = memoriju ovog programa (ništa se ne piše na disk)

# The sidebar browser's columns, status line and toolbar.
sidebar-columns.permissions = Dozvole
sidebar-columns.owner = Vlasnik
sidebar-columns.items-one = { $count } stavka
sidebar-columns.items-few = { $count } stavke
sidebar-columns.items-many = { $count } stavki
sidebar-columns.selected = izabrano: { $count }
sidebar-columns.hidden = skriveno: { $count }
sidebar-columns.filter = Filter: { $filter }
sidebar-columns.reset = Vrati kolone
sftp-tool.new-file = Novi fajl
sftp-tool.delete = Obriši
sftp-tool.hidden = Prikaži skrivene fajlove
sftp-tool.sudo = Koristi sudo
sftp-tool.copy-path = Kopiraj putanju
sftp-tool.path-to-terminal = Putanja u terminal
sftp-tool.follow = Prati folder terminala
sftp-tool.reason-root = Već si u najvišoj fascikli
sftp-tool.reason-no-selection = Prvo izaberi fajl ili fasciklu
sftp-tool.reason-no-remote = Nema udaljene strane za pregled
sftp-tool.reason-sudo-scp = sudo traži SFTP
sftp-tool.reason-sudo-busy = Čeka se na sudo
sftp-tool.reason-no-terminal = Nema terminala u koji bi se kucalo
path-box.completions = Poklapa se fascikli: { $count }
path-box.no-completion = Nijedna fascikla se ne poklapa
status.path-to-terminal = ukucano u terminal: { $count }
status.path-to-terminal-none = nema šta da se ukuca: terminal ne sluša
file-ops.operation.create-file = novi fajl
file-ops.new-file.title = Novi fajl
file-ops.new-file.text = Prazan fajl se pravi u folderu u kojem je pane i odmah se otvara za uređivanje.
file-ops.new-file.label = Ime fajla
file-ops.new-file.button = Napravi
cmd.sftp.touch.about = napravi prazan fajl, odbija ako ime postoji — `touch PATH`
transfer-confirm.title-download-one = Preuzmi „{ $name }“
transfer-confirm.title-download-few = Preuzmi { $count } stavke
transfer-confirm.title-download-many = Preuzmi { $count } stavki
transfer-confirm.title-upload-one = Otpremi „{ $name }“
transfer-confirm.title-upload-few = Otpremi { $count } stavke
transfer-confirm.title-upload-many = Otpremi { $count } stavki
transfer-confirm.title-move-one = Premesti „{ $name }“
transfer-confirm.title-move-few = Premesti { $count } stavke
transfer-confirm.title-move-many = Premesti { $count } stavki
transfer-confirm.go-download = Preuzmi
transfer-confirm.go-upload = Otpremi
transfer-confirm.go-move = Premesti
transfer-confirm.to-folder = U fasciklu
transfer-confirm.folder-help-local = Fascikla na ovom računaru.
transfer-confirm.folder-help-remote = Fascikla na serveru.
transfer-confirm.folder-empty = Upiši fasciklu u koju idu fajlovi.
transfer-confirm.browse = Pregledaj…
transfer-confirm.settings = Podešavanja prenosa
transfer-confirm.change = Promeni…
transfer-confirm.mode-binary = Binarno
transfer-confirm.mode-ascii = Tekst (ASCII)
transfer-confirm.keeps-attributes = čuva dozvole i vremena
transfer-confirm.drops-attributes = dozvole i vremena se ne čuvaju
transfer-confirm.background = Radi u pozadini (red)
transfer-confirm.dont-ask = Ne pitaj ponovo
transfer-confirm.move-warning = Originali se brišu posle kopiranja.
conflict-dialog.replace-newer = Zameni ako je novije
conflict-dialog.resume = Nastavi
conflict-dialog.resume-why-not = Nastavak traži fajl sa servera čija je kopija ovde kraća od originala.
transfer-confirm.originals-kept = Kopirano, ali ove originale nije moguće ukloniti: { $why }
transfer-confirm.entry-not-copied = { $path } nije kopirano
transfer-confirm.entry-changed = { $path } je promenjeno posle kopiranja
transfer-confirm.session-gone = Sesija za koju je prenos zatražen je zatvorena ili ponovo povezana — ništa nije poslato.
transfer-confirm.move-done = Premešteno: originali su obrisani.
transfer-confirm.move-kept = Jedna kopija nije završena, pa su originali zadržani.
transfer-queue.when-done-notice = Svi prenosi su gotovi.
transfer-queue.when-done-closed = Svi prenosi su gotovi: sesija je zatvorena.
transfer-queue.move-up = Pomeri gore
transfer-queue.move-down = Pomeri dole
transfer-queue.move-only-waiting = U redu se može pomeriti samo prenos koji čeka.
files-command.rename = Preimenuj
files-command.edit = Izmeni
files-command.copy = Kopiraj
files-command.move = Premesti
files-command.new-folder = Nova fascikla
files-command.delete = Obriši
files-command.properties = Svojstva
files-command.synchronize = Sinhronizuj…
files-command.compare = Uporedi…
files-command.later-part = Stiže u kasnijem delu
files-compare.status = { $different } različitih · { $only } samo ovde
transfer-queue.speed-limit = Brzina
transfer-queue.pause-all = Pauziraj sve
transfer-queue.resume-all = Nastavi sve
transfer-queue.when-done = Kada završi
transfer-queue.col-operation = Radnja
transfer-queue.col-source = Izvor
transfer-queue.col-destination = Odredište
transfer-queue.col-transferred = Preneto
transfer-queue.col-speed = Brzina
transfer-queue.col-eta = Preostalo
transfer-queue.col-progress = Napredak
transfer-queue.op-download = Preuzimanje
transfer-queue.op-upload = Otpremanje
transfer-queue.needs-answer = Čeka odgovor
transfer-queue.batch-files = { $count } fajlova
transfer-queue.speed-unlimited = Bez ograničenja
transfer-queue.speed-custom = Drugo…
transfer-queue.speed-mib = { $mib } MiB/s
transfer-queue.when-nothing = Ništa
transfer-queue.when-close = Zatvori sesiju
transfer-queue.when-notify = Obavesti
transfer-queue.speed-title = Ograničenje brzine
transfer-queue.speed-kib-label = Ograničenje u KiB/s (0 = bez)
transfer-queue.speed-bad = Upiši ceo broj KiB/s, ili 0 za bez ograničenja.
transfer-queue.line = { $count } prenosa · { $percent } % · { $speed }
settings-label-sftp-use_sudo = Koristi sudo u pregledaču
settings-doc-sftp-use_sudo = Pokreće SFTP kanal pregledača preko sudo na svakom serveru koji nema sopstveni prekidač.
settings-label-sftp-sudo_server_paths = Putanje sftp-server programa za sudo
settings-doc-sftp-sudo_server_paths = Programi sftp-server koji se probaju za sudo, redom, odvojeni zarezima.
sidebar-transfers.open = Otvori u Fajlovima
sidebar-transfers.open-short = Fajlovi
sidebar-transfers.more = još { $count }

command.key.remote.long-about =
    Ključevi koje server prihvata: prikaz, dodavanje, uklanjanje

    Menja `authorized_keys` naloga: menjaju se samo izabrani redovi, fajl se prethodno kopira i zamenjuje odjednom, a izmene koje bi vas zaključale se odbijaju.

command.key.remote.list.long-about =
    Prikaži ključeve koje host prihvata

    Kao root, `--user` bira drugi nalog, a `--all-users` prikazuje sve. `--group` prikazuje hostove iz foldera.

command.key.remote.add.long-about =
    Dodaj javni ključ na host

    Ključ zadajte sa `--key` (fajl), `--vault` (ključ ovog računara) ili `--line`. Privatni ključevi se odbijaju.

command.key.remote.remove.long-about =
    Ukloni ključ sa hosta, po otisku

    Ostali redovi ostaju nepromenjeni. Odbija se uklanjanje poslednjeg ključa vašeg naloga, kao i ključa kojim se povezujete ako nema drugog ispravnog.

command.history.long-about =
    Komande koje je ovaj program izvršio

    Od najstarije, najviše `cli.history_limit`. Lozinke se ne prihvataju u komandnoj liniji, pa ih u fajlu nema.

command.mcp.url.long-help =
    Razgovaraj sa MCP serverom preko mreže — URL slušaloca

    Na primer `http://127.0.0.1:7737`. `https` nije podržan.
command.bookmark.add.strict_host_key_checking.help = Sopstveni `StrictHostKeyChecking` ovog hosta: `yes`, `no`, `accept-new`, `ask` ili `inherit` za vrednost iz SSH konfiguracije
command.bookmark.edit.strict_host_key_checking.help = Sopstveni `StrictHostKeyChecking` ovog hosta: `yes`, `no`, `accept-new`, `ask` ili `inherit` za vrednost iz SSH konfiguracije
command.put.sudo.help = Upisuj kroz sudo na hostu; lozinka se traži na terminalu i ne čuva se
command.sftp.sudo.help = Pokreni SFTP server pod sudo na hostu
command.sftp.sudo.long-help =
    Pokreni SFTP server pod sudo na hostu

    Opcija ide pre hosta i ne kombinuje se sa `--scp`. Putanje su `sftp.sudo_server_paths`, a sudo lozinka se traži na terminalu i ne čuva se.

command.mcp.stdin.help = Pročitaj glavnu lozinku trezora sa standardnog ulaza
transfer-queue.no-journal = Ovaj prozor nema dnevnik prenosa
