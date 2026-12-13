// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { DatabaseBackup } from "lucide-react";
import { apiGet } from "../lib/api";
import { hasPermission, useMe } from "../lib/me";
import { useT } from "../i18n";

type BackupState = { state: "none" | "ok" | "stale" | "failed"; reason: string | null };

/** "Backups are not running", on every page, for people who can see Server health. */
export function BackupNag() {
  const { t } = useT();
  const { state } = useMe();
  const allowed = state.status === "ready" && hasPermission(state.me, "admin.system.view");
  const [backup, setBackup] = useState<BackupState | null>(null);
  useEffect(() => {
    if (!allowed) return;
    apiGet<BackupState>("/api/v1/admin/backup")
      .then(setBackup)
      .catch(() => {});
  }, [allowed]);
  if (!backup || (backup.state !== "failed" && backup.state !== "stale")) return null;
  return (
    <div className="mb-4 flex flex-wrap items-center gap-2 rounded-xl border border-crit/30 bg-crit/10 px-4 py-2 text-xs text-crit">
      <DatabaseBackup className="h-4 w-4" />
      <span className="flex-1">
        {backup.state === "failed" ? t("backupNag.failed", { reason: backup.reason ?? "" }) : t("backupNag.stale")}
      </span>
      <Link to="/admin/health" className="font-semibold text-crit hover:underline">
        {t("backupNag.details")}
      </Link>
    </div>
  );
}
