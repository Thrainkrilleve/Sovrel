// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// A Markdown plugin (for Sätteri, Astro's Markdown processor) so the pages in docs/ work
// unchanged on the Starlight site:
//  1. Drop the page's `# ` heading: Starlight shows the title itself (see loader.mjs).
//  2. Turn links between pages (`Installation.md#2-set-up-postgresql`) into site URLs
//     (`/wiki/Installation/#2-set-up-postgresql`), in the reader's language.
//     A link to a file the site doesn't publish goes to the file on GitHub instead.

import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { DOCS_DIR, PAGES, headingIdsOf, slugOf, splitLocale } from '../pages.mjs';

const GITHUB = 'https://github.com/Thrainkrilleve/Sovrel/blob/main/docs/';

export function sovrelMarkdown({ base }) {
  const root = base.endsWith('/') ? base : `${base}/`;
  return ({ fileURL }) => {
    const abs = fileURL && fileURLToPath(fileURL);
    const inDocs = Boolean(abs && abs.startsWith(DOCS_DIR));
    // The changelog is rendered from a string (no file under docs/), and its links are
    // repo-root paths such as docs/wiki/Operations.md. Rewrite those too.
    const isChangelog = Boolean(abs && path.basename(abs) === 'CHANGELOG.md');
    if (!inDocs && !isChangelog && abs) return null;
    const rel = inDocs ? path.relative(DOCS_DIR, abs).split(path.sep).join('/') : '';
    const { locale } = inDocs ? splitLocale(rel) : { locale: undefined };
    let titleDropped = false;

    const rewrite = (url) => {
      if (!url || /^[a-z][a-z0-9+.-]*:/i.test(url) || url.startsWith('#') || url.startsWith('/')) return;
      const [target, hash] = url.split('#');
      if (!target.endsWith('.md')) return;
      let resolved;
      if (inDocs) {
        resolved = path.posix.normalize(path.posix.join(path.posix.dirname(rel), target));
      } else if (target.startsWith('docs/')) {
        resolved = target.slice('docs/'.length);
      } else {
        return;
      }
      const { source } = splitLocale(resolved);
      const anchor = hash ? `#${hash}` : '';
      if (!PAGES.includes(source)) return `${GITHUB}${resolved}${anchor}`;
      const parts = [locale, slugOf(source)].filter(Boolean).join('/');
      return `${root}${parts ? `${parts}/` : ''}${anchor}`;
    };

    return {
      name: 'sovrel-markdown',
      heading(node, ctx) {
        // Only the how-to pages use their first heading as the Starlight title.
        if (!inDocs) return;
        if (node.depth === 1 && !titleDropped) {
          titleDropped = true;
          ctx.removeNode(node);
        }
      },
      link(node, ctx) {
        const url = rewrite(node.url);
        if (url) ctx.setProperty(node, 'url', url);
      },
      definition(node, ctx) {
        const url = rewrite(node.url);
        if (url) ctx.setProperty(node, 'url', url);
      },
    };
  };
}

/**
 * Cloudflare Email Obfuscation rewrites text that looks like `user@host` inside code samples
 * (`devpass@127.0.0.1`, `host@0.1.2`). The HTML comments are the switch Cloudflare documents
 * for leaving a region alone. They only help once the page is served through Cloudflare.
 */
export function sovrelEmailOff() {
  return {
    name: 'sovrel-email-off',
    element: {
      filter: ['pre', 'code'],
      visit(node, ctx) {
        if (!ctx.textContent(node).includes('@')) return;
        if (node.tagName === 'code') {
          const parent = ctx.parent(node);
          if (parent && parent.type === 'element' && parent.tagName === 'pre') return;
        }
        ctx.insertBefore(node, { type: 'comment', value: 'email_off' });
        ctx.insertAfter(node, { type: 'comment', value: 'email_on' });
      },
    },
  };
}

/**
 * Gives a translated page's headings the anchor ids of its English page, so links to a heading
 * (`Installation.md#2-set-up-postgresql`, or an old link from outside) work in every language.
 * A translation must keep the English page's headings: same number, same levels, same order.
 * The build fails if it doesn't, naming the page.
 */
export function sovrelHeadingIds() {
  return ({ fileURL }) => {
    const abs = fileURL && fileURLToPath(fileURL);
    if (!abs || !abs.startsWith(DOCS_DIR)) return null;
    const rel = path.relative(DOCS_DIR, abs).split(path.sep).join('/');
    const { locale, source } = splitLocale(rel);
    if (!locale) return null;
    const english = headingIdsOf(path.join(DOCS_DIR, source));
    let i = 0;
    return {
      name: 'sovrel-heading-ids',
      element: {
        filter: ['h2', 'h3', 'h4', 'h5', 'h6'],
        visit(node, ctx) {
          const want = english[i++];
          const depth = Number(node.tagName[1]);
          if (!want || want.depth !== depth) {
            throw new Error(
              `${rel}: heading ${i} ("${ctx.textContent(node)}", h${depth}) doesn't match ${source} ` +
                `(${want ? `h${want.depth} #${want.id}` : 'no heading there'}). ` +
                'A translation keeps the English headings: same number, levels and order.',
            );
          }
          ctx.setProperty(node, 'id', want.id);
        },
      },
      after() {
        if (i !== english.length) {
          throw new Error(`${rel}: ${i} headings, but ${source} has ${english.length}. A translation keeps the English headings.`);
        }
      },
    };
  };
}
