// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { defineCollection, z } from 'astro:content';
import { i18nLoader } from '@astrojs/starlight/loaders';
import { docsSchema, i18nSchema } from '@astrojs/starlight/schema';
import { blogSchema } from 'starlight-blog/schema';
import { changelogsLoader } from 'starlight-changelogs/loader';
import { glossarySchema } from 'starlight-static-glossary/schema';
import { topicSchema } from 'starlight-sidebar-topics/schema';
import { starlightTagsExtension } from 'starlight-tags';
import { docsFolderLoader } from './loader.mjs';
import english from './content/i18n/en.json';

export const collections = {
  // Pages come from docs/ at the repository root; see loader.mjs. The extra fields belong to
  // the plugins in astro.config.mjs: blog posts (docs/blog/), sidebar topics, tags and the
  // glossary switch.
  docs: defineCollection({
    loader: docsFolderLoader(),
    schema: docsSchema({
      extend: (context) =>
        blogSchema(context).merge(topicSchema).merge(starlightTagsExtension).merge(glossarySchema()),
    }),
  }),
  // UI strings: one JSON file per language in src/content/i18n/, translated in Weblate.
  // Starlight ships its own UI strings in 40 languages; ours are the sidebar labels, and every
  // key in en.json is allowed.
  i18n: defineCollection({
    loader: i18nLoader(),
    schema: i18nSchema({
      extend: z.object(Object.fromEntries(Object.keys(english).map((key) => [key, z.string().optional()]))),
    }),
  }),
  // The changelog section (/changelog/), read from CHANGELOG.md at the repository root.
  // Older headings are "v0.5.1 (2026-12-12)". From 0.6.0 they are Keep a Changelog
  // "[0.6.0] - 2026-12-13". Either way the title is "v0.6.0". "Unreleased" is left out:
  // the plugin would mark it as the latest release.
  changelogs: defineCollection({
    loader: changelogsLoader([
      {
        provider: 'keep-a-changelog',
        base: 'changelog',
        changelog: '../CHANGELOG.md',
        process: ({ title }) => {
          const keep = title.match(/^\[(\d+\.\d+\.\d+)\] - \d{4}-\d{2}-\d{2}$/);
          if (keep) return `v${keep[1]}`;
          return title.replace(/\s*\(.*\)\s*$/, '');
        },
      },
    ]),
  }),
};
