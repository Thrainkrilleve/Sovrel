<!-- Übersetzung von Emergency.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Notfall-Widerruf

Jede ESI-Freigabe über Admin → Notfall widerrufen. Der Notfallplan ist die längere Fassung.

## Notfall-Widerruf

**Admin → Notfall** (Berechtigung `admin.emergency.revoke`; ein Superadmin hat sie ohne
Vergabe) widerruft ESI-Refresh-Tokens bei CCP, löscht den gespeicherten Geheimtext, beendet jede Sovrel-
Sitzung und jedes OIDC-Access- und -Refresh-Token und kann den Wartungsmodus einschalten. Die
Bestätigungsphrase steht auf der Seite. Ein einzelner Pilot kann von derselben Seite aus widerrufen werden, und einen Piloten
zu bannen führt den Widerruf dieses Piloten aus, bevor das lokale Token gelöscht wird. Siehe
[das Notfall-Runbook](../security/incident-runbook.md). Access-Tokens, die CCP bereits ausgestellt hat,
funktionieren noch etwa 20 Minuten. Eine Zeile, die bei CCP scheitert, wird hier trotzdem gelöscht und kann also nicht
erneut versucht werden; setze die EVE-Anwendung zurück, wenn diese Freigaben sterben müssen.

**Verbunden, aber die Seite zeigt einen Fehler:** Prüfe, dass `PUBLIC_URL` die Adresse des Tunnels ist (die
Seite warnt, wenn nicht) und dass kein anderer Tunnel in deinem Cloudflare-Konto denselben Hostnamen bedient.
