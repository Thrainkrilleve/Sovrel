// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { useCallback, useEffect, useState } from "react";
import { Download, Loader2, Play, Plus, Trash2, Upload } from "lucide-react";
import { apiGet, apiSend, errorMessage } from "../lib/api";

const card = "rounded-2xl border border-line bg-surface p-4";
const input =
  "rounded-lg border border-line bg-canvas px-3 py-1.5 text-sm text-slate-100 placeholder:text-slate-500 focus:border-accent focus:outline-none";
const button =
  "inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-1.5 text-xs text-slate-200 hover:border-accent disabled:opacity-50";

type Json = Record<string, unknown>;
type Logic = { op: "and" | "or"; conditions: Node[] };
type Node = Logic | Json;

interface CatalogType {
  type: string;
  label: string;
  help: string;
  example: Json;
}
interface Catalog {
  schema: number;
  severities: string[];
  scopes: { value: string; label: string }[];
  thresholds: string[];
  types: CatalogType[];
}
interface RuleRow {
  id: string;
  pack_key: string | null;
  pack_name: string | null;
  name: string;
  description: string;
  severity: string;
  scope: string;
  enabled: boolean;
  logic: Logic;
  version: number;
  updated_at: string;
  last_matched_at: string | null;
  last_matched_count: number;
}
interface RuleList {
  starter: { imported: boolean; total: number; enabled: number };
  rules: RuleRow[];
}
interface CharacterHit {
  character_id: number;
  name: string;
}
interface Step {
  label: string;
  matched: boolean;
  detail: string;
  note: string | null;
}
interface Preview {
  matched: boolean;
  character_name: string;
  summary: string;
  notes: string[];
  steps: Step[];
}

const OPTIONS: Record<string, string[]> = {
  "isk_transfer.direction": ["to", "from", "either"],
  "mail_with.direction": ["from", "to", "either"],
  "contract.direction": ["issued", "received", "either"],
  "killmail.role": ["victim", "attacker", "either"],
  "standing.compare": ["at_or_below", "at_or_above"],
  "character_age.compare": ["younger_than", "older_than"],
  "skill_points.compare": ["below", "at_or_above"],
  "standing.contact_type": ["any", "character", "corporation", "alliance"],
  "listed_tenure.kind": ["corporation", "alliance", "either"],
  "membership.kind": ["corporation", "alliance", "either"],
  "membership.list": ["hostile", "blacklist", "either"],
  "killmail.party": ["hostile", "friendly", "blacklist", "any_player", "same_corporation"],
  party: ["hostile", "friendly", "blacklist", "any_player"],
};
const HELP: Record<string, string> = {
  direction: "Which way the transfer, mail or contract has to go.",
  party: "Hostile and blacklist follow the lists on this page. Or type EVE ids.",
  min_isk: "Smallest amount that counts.",
  within_days: "How far back to look.",
  max_days: "A stay shorter than this is a hop.",
  min_hops: "How many short stays are needed.",
  min_days: "Total days in matching groups.",
  kind: "Corporation, alliance, or either.",
  compare: "Which side of the line matches.",
  value: "The standing line, from -10 to 10.",
  contact_type: "Limit which contacts count.",
  min_characters: "How many characters are needed.",
  outside_only: "Skip corporations that belong to this organisation.",
  list: "Hostile includes blacklists. Blacklist is only a blacklist entry.",
  role: "Where this character sits on the killmail.",
  days: "Age in days.",
  points: "Total skill points.",
};
const UNITS: Record<string, string> = {
  min_isk: "ISK",
  within_days: "days",
  max_days: "days",
  min_days: "days",
  days: "days",
  points: "skill points",
  value: "standing",
  min_characters: "characters",
  min_hops: "stays",
};

const isGroup = (node: Node): node is Logic =>
  typeof node === "object" && node !== null && "op" in node && "conditions" in node;

function blank(catalog: Catalog | null): Logic {
  const example = catalog?.types[0]?.example ?? { type: "membership", list: "hostile", kind: "either" };
  return { op: "and", conditions: [structuredClone(example)] };
}

export function RulesTab() {
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [list, setList] = useState<RuleList | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [severity, setSeverity] = useState("medium");
  const [scope, setScope] = useState("both");
  const [enabled, setEnabled] = useState(false);
  const [logic, setLogic] = useState<Logic>({ op: "and", conditions: [] });
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<CharacterHit[]>([]);
  const [characterId, setCharacterId] = useState<number | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);

  const reload = useCallback(() => {
    apiGet<RuleList>("/api/v1/reporter/rules")
      .then(setList)
      .catch((e) => setError(errorMessage(e)));
  }, []);

  useEffect(() => {
    apiGet<Catalog>("/api/v1/reporter/rules/catalog")
      .then((c) => {
        setCatalog(c);
        setLogic(blank(c));
      })
      .catch((e) => setError(errorMessage(e)));
    reload();
  }, [reload]);

  const run = async (f: () => Promise<string | void>) => {
    setBusy(true);
    setMessage(null);
    try {
      const text = await f();
      if (text) setMessage({ ok: true, text });
    } catch (e) {
      setMessage({ ok: false, text: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  const loadRule = (rule: RuleRow) => {
    setEditing(rule.id);
    setName(rule.name);
    setDescription(rule.description);
    setSeverity(rule.severity);
    setScope(rule.scope);
    setEnabled(rule.enabled);
    setLogic(structuredClone(rule.logic));
    setPreview(null);
  };

  const clearForm = () => {
    setEditing(null);
    setName("");
    setDescription("");
    setSeverity("medium");
    setScope("both");
    setEnabled(false);
    setLogic(blank(catalog));
    setPreview(null);
  };

  const body = () => ({ name, description, severity, scope, enabled, logic });

  if (error) return <p className="text-sm text-red-300">{error}</p>;
  if (!catalog || !list) return <Loader2 className="mx-auto h-5 w-5 animate-spin text-slate-500" />;

  return (
    <div className="space-y-4">
      <section className={`${card} space-y-3`}>
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="flex-1 text-sm font-semibold text-slate-200">Rules</h2>
          <button type="button" className={button} disabled={busy} onClick={() => run(async () => exportPack())}>
            <Download className="h-3.5 w-3.5" /> Export
          </button>
          <label className={button}>
            <Upload className="h-3.5 w-3.5" /> Import
            <input
              type="file"
              accept="application/json"
              className="hidden"
              onChange={(e) => {
                const file = e.target.files?.[0];
                e.target.value = "";
                if (!file) return;
                void run(async () => {
                  const text = await file.text();
                  const parsed: unknown = JSON.parse(text);
                  const res = await apiSend<{ created: number; updated: number }>("POST", "/api/v1/reporter/rules/import", parsed);
                  reload();
                  return `Imported ${res?.created ?? 0} new, updated ${res?.updated ?? 0}.`;
                });
              }}
            />
          </label>
          <button
            type="button"
            className={button}
            disabled={busy}
            onClick={() =>
              run(async () => {
                const enable = list.starter.imported && list.starter.enabled < list.starter.total;
                const res = await apiSend<{ created: number; updated: number }>("POST", "/api/v1/reporter/rules/starter", {
                  enable,
                });
                reload();
                return enable
                  ? "Starter pack enabled."
                  : `Starter pack added (${res?.created ?? 0} rules, still off).`;
              })
            }
          >
            {list.starter.imported ? "Enable starter pack" : "Add starter pack"}
          </button>
        </div>
        <p className="text-xs text-slate-400">
          Rules are stored in this install's database. They are not compiled in, and you do not publish them. A pack import is checked first: one bad condition rejects the whole file.
          {list.starter.imported && ` Starter pack: ${list.starter.enabled} of ${list.starter.total} on.`}
        </p>
        {list.rules.length === 0 ? (
          <p className="text-sm text-slate-400">No rules yet. Add one below, or start from the starter pack. Those rules stay off until you enable them.</p>
        ) : (
          <ul className="divide-y divide-line/70">
            {list.rules.map((rule) => (
              <li key={rule.id} className="flex flex-wrap items-center gap-3 py-2">
                <button type="button" className="min-w-0 flex-1 text-left" onClick={() => loadRule(rule)}>
                  <span className="block text-sm text-slate-100">{rule.name}</span>
                  <span className="text-[11px] text-slate-500">
                    {rule.severity} · {rule.scope}
                    {rule.pack_name ? ` · ${rule.pack_name}` : ""} ·{" "}
                    {rule.last_matched_at
                      ? `last matched ${rule.last_matched_count} on ${new Date(rule.last_matched_at).toLocaleString()}`
                      : "never matched"}
                  </span>
                </button>
                <label className="flex items-center gap-1.5 text-xs text-slate-300">
                  <input
                    type="checkbox"
                    checked={rule.enabled}
                    onChange={(e) =>
                      run(async () => {
                        await apiSend("POST", `/api/v1/reporter/rules/${rule.id}/enabled`, { enabled: e.target.checked });
                        reload();
                      })
                    }
                  />
                  On
                </label>
                <button
                  type="button"
                  className="text-slate-500 hover:text-red-300"
                  aria-label={`Delete ${rule.name}`}
                  onClick={() =>
                    window.confirm(`Delete “${rule.name}”?`) &&
                    run(async () => {
                      await apiSend("DELETE", `/api/v1/reporter/rules/${rule.id}`);
                      if (editing === rule.id) clearForm();
                      reload();
                    })
                  }
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className={`${card} space-y-3`}>
        <div className="flex items-center gap-2">
          <h2 className="flex-1 text-sm font-semibold text-slate-200">{editing ? "Edit rule" : "New rule"}</h2>
          {editing && (
            <button type="button" className={button} onClick={clearForm}>
              <Plus className="h-3.5 w-3.5" /> New
            </button>
          )}
        </div>
        <label className="block text-xs text-slate-400">
          Name
          <input className={`${input} mt-1 w-full`} value={name} maxLength={80} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="block text-xs text-slate-400">
          Description
          <textarea
            className={`${input} mt-1 w-full`}
            rows={2}
            maxLength={500}
            value={description}
            onChange={(e) => setDescription(e.target.value)}
          />
        </label>
        <div className="flex flex-wrap gap-3">
          <label className="text-xs text-slate-400">
            Severity
            <select className={`${input} mt-1 block`} value={severity} onChange={(e) => setSeverity(e.target.value)}>
              {catalog.severities.map((s) => (
                <option key={s} value={s}>
                  {s}
                </option>
              ))}
            </select>
          </label>
          <label className="text-xs text-slate-400">
            Scope
            <select className={`${input} mt-1 block`} value={scope} onChange={(e) => setScope(e.target.value)}>
              {catalog.scopes.map((s) => (
                <option key={s.value} value={s.value}>
                  {s.label}
                </option>
              ))}
            </select>
          </label>
          <label className="flex items-end gap-2 pb-1 text-xs text-slate-300">
            <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
            Enabled
          </label>
        </div>

        <GroupEditor
          group={logic}
          depth={0}
          catalog={catalog}
          onChange={setLogic}
        />

        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className={button}
            disabled={busy}
            onClick={() =>
              run(async () => {
                if (editing) {
                  await apiSend("PUT", `/api/v1/reporter/rules/${editing}`, body());
                  reload();
                  return "Saved.";
                }
                const res = await apiSend<{ id: string }>("POST", "/api/v1/reporter/rules", body());
                if (res?.id) setEditing(res.id);
                reload();
                return "Created.";
              })
            }
          >
            Save
          </button>
        </div>
        {message && <p className={`text-xs ${message.ok ? "text-emerald-300" : "text-red-300"}`}>{message.text}</p>}
      </section>

      <section className={`${card} space-y-3`}>
        <h2 className="text-sm font-semibold text-slate-200">Test against a character</h2>
        <p className="text-xs text-slate-400">Runs the rule in the form. It does not write a finding.</p>
        <div className="flex flex-wrap gap-2">
          <input
            className={`${input} w-64`}
            placeholder="Character name"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <button
            type="button"
            className={button}
            onClick={() =>
              run(async () => {
                const rows = await apiGet<CharacterHit[]>(`/api/v1/reporter/rules/characters?q=${encodeURIComponent(query)}`);
                setHits(rows);
                if (rows.length === 1) setCharacterId(rows[0].character_id);
              })
            }
          >
            Find
          </button>
        </div>
        {hits.length > 0 && (
          <ul className="space-y-1">
            {hits.map((hit) => (
              <li key={hit.character_id}>
                <button
                  type="button"
                  className={`text-sm ${characterId === hit.character_id ? "text-accent" : "text-slate-200"}`}
                  onClick={() => setCharacterId(hit.character_id)}
                >
                  {hit.name}
                </button>
              </li>
            ))}
          </ul>
        )}
        <button
          type="button"
          className={button}
          disabled={busy || characterId == null}
          onClick={() =>
            run(async () => {
              const res = await apiSend<Preview>("POST", "/api/v1/reporter/rules/test", {
                character_id: characterId,
                rule_id: editing,
                rule: body(),
              });
              if (res) setPreview(res);
              return res?.matched ? "Matched." : "No match.";
            })
          }
        >
          <Play className="h-3.5 w-3.5" /> Test
        </button>
        {preview && (
          <div className="space-y-1 text-xs text-slate-300">
            <p>
              {preview.character_name}: {preview.summary}
            </p>
            {preview.notes.map((note) => (
              <p key={note} className="text-slate-400">
                {note}
              </p>
            ))}
            <ul className="space-y-1">
              {preview.steps.map((step, i) => (
                <li key={`${step.label}-${i}`}>
                  {step.matched ? "Yes" : "No"} · {step.label}
                  {step.detail ? ` — ${step.detail}` : ""}
                  {step.note ? ` (${step.note})` : ""}
                </li>
              ))}
            </ul>
          </div>
        )}
      </section>
    </div>
  );
}

async function exportPack() {
  const data = await apiGet<unknown>("/api/v1/reporter/rules/export");
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = "sovrel-rules.json";
  link.click();
  URL.revokeObjectURL(url);
  return "Exported.";
}

function GroupEditor({
  group,
  depth,
  catalog,
  onChange,
}: {
  group: Logic;
  depth: number;
  catalog: Catalog;
  onChange: (next: Logic) => void;
}) {
  const setNode = (index: number, node: Node) => {
    const conditions = group.conditions.slice();
    conditions[index] = node;
    onChange({ ...group, conditions });
  };
  return (
    <div className="space-y-2 rounded-xl border border-line/80 p-3">
      <label className="text-xs text-slate-400">
        Match
        <select
          className={`${input} ml-2`}
          value={group.op}
          onChange={(e) => onChange({ ...group, op: e.target.value === "or" ? "or" : "and" })}
        >
          <option value="and">all conditions (AND)</option>
          <option value="or">any condition (OR)</option>
        </select>
      </label>
      {group.conditions.map((node, index) => (
        <div key={index} className="space-y-2">
          {isGroup(node) ? (
            <GroupEditor group={node} depth={depth + 1} catalog={catalog} onChange={(next) => setNode(index, next)} />
          ) : (
            <ConditionEditor
              condition={node}
              catalog={catalog}
              onChange={(next) => setNode(index, next)}
            />
          )}
          <button
            type="button"
            className="text-[11px] text-slate-500 hover:text-red-300"
            onClick={() => onChange({ ...group, conditions: group.conditions.filter((_, i) => i !== index) })}
          >
            Remove
          </button>
        </div>
      ))}
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className={button}
          onClick={() => onChange({ ...group, conditions: [...group.conditions, structuredClone(catalog.types[0].example)] })}
        >
          <Plus className="h-3.5 w-3.5" /> Condition
        </button>
        {depth === 0 && (
          <button
            type="button"
            className={button}
            onClick={() =>
              onChange({
                ...group,
                conditions: [...group.conditions, { op: "or", conditions: [structuredClone(catalog.types[0].example)] }],
              })
            }
          >
            <Plus className="h-3.5 w-3.5" /> Group
          </button>
        )}
      </div>
    </div>
  );
}

function ConditionEditor({
  condition,
  catalog,
  onChange,
}: {
  condition: Json;
  catalog: Catalog;
  onChange: (next: Json) => void;
}) {
  const type = String(condition.type ?? "");
  const meta = catalog.types.find((t) => t.type === type);
  const set = (key: string, value: unknown) => onChange({ ...condition, [key]: value });
  return (
    <div className="space-y-2">
      <label className="block text-xs text-slate-400">
        Condition
        <select
          className={`${input} mt-1 block`}
          value={type}
          onChange={(e) => {
            const next = catalog.types.find((t) => t.type === e.target.value);
            if (next) onChange(structuredClone(next.example));
          }}
        >
          {catalog.types.map((t) => (
            <option key={t.type} value={t.type}>
              {t.label}
            </option>
          ))}
        </select>
      </label>
      {meta && <p className="text-[11px] text-slate-500">{meta.help}</p>}
      {Object.keys(condition)
        .filter((key) => key !== "type")
        .map((key) => (
          <Field
            key={key}
            typeName={type}
            name={key}
            value={condition[key]}
            thresholds={catalog.thresholds}
            onChange={(value) => set(key, value)}
          />
        ))}
    </div>
  );
}

function Field({
  typeName,
  name,
  value,
  thresholds,
  onChange,
}: {
  typeName: string;
  name: string;
  value: unknown;
  thresholds: string[];
  onChange: (value: unknown) => void;
}) {
  const help = HELP[name];
  const unit = UNITS[name];
  const options = OPTIONS[`${typeName}.${name}`] ?? (name === "party" ? OPTIONS.party : undefined);
  return (
    <label className="block text-xs text-slate-400">
      <span>
        {name.replaceAll("_", " ")}
        {unit ? ` (${unit})` : ""}
      </span>
      {help && <span className="mt-0.5 block text-[11px] text-slate-500">{help}</span>}
      <span className="mt-1 block">
        {typeof value === "boolean" ? (
          <input type="checkbox" checked={value} onChange={(e) => onChange(e.target.checked)} />
        ) : typeof value === "number" ? (
          <input
            className={`${input} w-32`}
            inputMode="numeric"
            value={String(value)}
            onChange={(e) => onChange(Number(e.target.value))}
          />
        ) : isIdParty(value) || value === "ids" ? (
          <span className="flex flex-wrap items-center gap-2">
            <input
              className={`${input} w-64`}
              placeholder="EVE ids, separated by commas"
              defaultValue={isIdParty(value) ? value.ids.join(", ") : ""}
              onBlur={(e) =>
                onChange({
                  ids: e.target.value
                    .split(/[,\s]+/)
                    .map((part) => Number(part))
                    .filter((n) => Number.isFinite(n) && n > 0),
                })
              }
            />
            <button type="button" className={button} onClick={() => onChange("hostile")}>
              Use a list
            </button>
          </span>
        ) : options && typeof value === "string" ? (
          <select className={input} value={value} onChange={(e) => onChange(e.target.value)}>
            {options.map((option) => (
              <option key={option} value={option}>
                {option}
              </option>
            ))}
            {name === "party" && <option value="ids">specific ids</option>}
          </select>
        ) : isNumberSpec(value) ? (
          <NumberSpecField spec={value} thresholds={thresholds} onChange={onChange} />
        ) : (
          <input className={`${input} w-full`} value={typeof value === "string" ? value : ""} onChange={(e) => onChange(e.target.value)} />
        )}
      </span>
    </label>
  );
}

function NumberSpecField({
  spec,
  thresholds,
  onChange,
}: {
  spec: { value?: number; threshold?: string };
  thresholds: string[];
  onChange: (value: unknown) => void;
}) {
  const usingThreshold = typeof spec.threshold === "string";
  return (
    <span className="flex flex-wrap items-center gap-2">
      <select
        className={input}
        value={usingThreshold ? "threshold" : "value"}
        onChange={(e) =>
          onChange(e.target.value === "threshold" ? { threshold: thresholds[0] ?? "" } : { value: spec.value ?? 0 })
        }
      >
        <option value="value">Number</option>
        <option value="threshold">Threshold</option>
      </select>
      {usingThreshold ? (
        <select className={input} value={spec.threshold} onChange={(e) => onChange({ threshold: e.target.value })}>
          {thresholds.map((key) => (
            <option key={key} value={key}>
              {key}
            </option>
          ))}
        </select>
      ) : (
        <input
          className={`${input} w-36`}
          inputMode="decimal"
          value={spec.value ?? ""}
          onChange={(e) => onChange({ value: Number(e.target.value) })}
        />
      )}
    </span>
  );
}

function isNumberSpec(value: unknown): value is { value?: number; threshold?: string } {
  return typeof value === "object" && value !== null && ("value" in value || "threshold" in value) && !("ids" in value);
}

function isIdParty(value: unknown): value is { ids: number[] } {
  return typeof value === "object" && value !== null && "ids" in value && Array.isArray((value as { ids: unknown }).ids);
}
