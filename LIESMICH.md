# World of Soulscraft Begleit-App

![World of Soulscraft](assets/banner.png)

Windows-App zum WoW-Forever-Addon **[World of Soulscraft](https://www.curseforge.com/wow/addons/world-of-soulscraft)**. Sie trägt deine Zeiten in die gemeinsame Bestenliste ein, holt die Bestenliste ins Spiel und sichert deine Spielstände. Das Addon läuft auch ohne sie.

**[Neueste Version herunterladen](../../releases/latest)** (`WorldOfSoulscraft-Companion-Setup.exe`, Windows 10 und 11, 64 Bit)

## Installieren

1. Installiere [World of Soulscraft über CurseForge](https://www.curseforge.com/wow/addons/world-of-soulscraft) und logge dich einmal mit einem Charakter ein.
2. Lade das Setup herunter und starte es. Administratorrechte braucht es nicht.
3. Öffne die App und melde dich mit Discord oder Twitch an.
4. Gib im Spiel `/reload` ein. Die Bestenliste ist da.

Das Setup ist nicht signiert, darum meldet Windows eventuell „Der Computer wurde durch Windows geschützt“. Klicke auf **Weitere Informationen** und dann auf **Trotzdem ausführen**. Bei jeder Version steht die SHA-256-Prüfsumme der Setup-Datei, und unter [Actions](../../actions) siehst du, wie sie gebaut wurde.

Die App meldet sich, wenn es eine neue Version gibt, und zeigt, was sich geändert hat. Klicke auf **Jetzt installieren**, dann aktualisiert sie sich und startet neu. In den Einstellungen kannst du erlauben, dass sie Updates von selbst installiert, solange WoW zu ist. Version 1.0.0 kann das noch nicht: Starte dafür einmal das neue Setup. Deine Einstellungen bleiben.

## Was sie macht

- Sie liest die Speicherdatei, die WoW bei `/reload` und beim Ausloggen schreibt, lädt deinen Eintrag hoch und holt die Bestenliste. Im Spiel erscheint sie nach dem nächsten `/reload`
- Sie bewahrt Kopien deiner Speicherdateien auf: die drei neuesten und zehn Tage lang die letzte jedes Tages. Wiederherstellen kannst du sie in der App, solange WoW zu ist
- Sie bleibt auf Wunsch neben der Uhr, wenn du das Fenster schließt, und kann mit Windows starten
- Sie spricht Deutsch, Englisch, Französisch, Spanisch, Italienisch, Portugiesisch, Russisch, Koreanisch und Chinesisch (vereinfacht und traditionell)

Sie liest nicht den Arbeitsspeicher von WoW und drückt keine Tasten.

## Deine Daten

Die App sendet deinen Soulscraft-Eintrag und die deiner Koop-Partner: Seelen-ID, Soulscraft-Name, Klasse und Zeiten. WoW-Account und Charaktername sendet sie nicht. Von der Anmeldung speichert der Server eine verschlüsselte Kennnummer, keinen Namen und keine E-Mail. Uploads, Anmeldungen und Fehler werden 90 Tage lang protokolliert, ohne IP-Adresse. Beim Start und einmal am Tag fragt die App bei GitHub nach einer neuen Version, dabei sieht GitHub deine IP-Adresse. **Meine Daten löschen** in der App entfernt deinen Eintrag vom Server.

## Etwas geht nicht?

Klicke mit der rechten Maustaste auf das Symbol neben der Uhr und wähle **Fehlerbericht senden**. Du bekommst einen Code. Schreib ihn in ein [Issue](../../issues) oder auf [CurseForge](https://www.curseforge.com/wow/addons/world-of-soulscraft) und erzähl, was passiert ist. Anmeldedaten und die Namen von Windows-Benutzer, WoW-Account und Charakteren stehen nicht im Protokoll. Mit **Log-Ordner öffnen** kannst du selbst nachsehen.

## Deinstallieren

Windows-Einstellungen → Apps → World of Soulscraft Companion. Einstellungen und Spielstand-Sicherungen bleiben in `%APPDATA%\SoulscraftApp` und `%LOCALAPPDATA%\SoulscraftApp`. Wenn du sie nicht mehr brauchst, lösche diese Ordner.

World of Warcraft ist eine Marke von Blizzard Entertainment. Dieses Projekt steht in keiner Verbindung zu Blizzard.
