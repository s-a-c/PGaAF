import { defineCollection } from 'astro:content';
import { z } from 'astro/zod';
import { docsLoader } from '@astrojs/starlight/loaders';
import { docsSchema } from '@astrojs/starlight/schema';

const isoDate = z
  .string()
  .regex(/^\d{4}-\d{2}-\d{2}$/)
  .refine((value) => {
    const date = new Date(`${value}T00:00:00Z`);
    return !Number.isNaN(date.valueOf()) && date.toISOString().startsWith(value);
  });

const date = z
  .union([isoDate, z.date().refine((value) => !Number.isNaN(value.valueOf()))])
  .transform((value) => (value instanceof Date ? value.toISOString().slice(0, 10) : value));

const stringList = z
  .union([z.array(z.string()), z.string()])
  .transform((val) => {
    if (Array.isArray(val)) return val;
    const cleaned = val.replace(/^\\?\[|\\?\]$/g, '').trim();
    return cleaned ? cleaned.split(',').map((t) => t.trim().replace(/^['"]|['"]$/g, '')) : [];
  });

export const collections = {
  docs: defineCollection({
    loader: docsLoader(),
    schema: docsSchema({
      extend: z.object({
        title: z.string().trim().min(1),
        description: z.string().trim().min(1),
        tableOfContents: z
          .object({
            minHeadingLevel: z.number().default(2),
            maxHeadingLevel: z.number().default(3),
          })
          .default({ minHeadingLevel: 2, maxHeadingLevel: 3 }),
        type: z.enum([
          'concept',
          'playbook',
          'reference',
          'entity',
          'decision',
          'spec',
          'plan',
          'research',
          'report',
          'index',
          'contents',
          'handoff',
          // Existing docs/ values preserved without mutating authored specs.
          'architecture',
          'design',
        ]),
        tags: stringList,
        timestamp: date,
        provenance: z.enum(['agent', 'human', 'mixed']).default('agent'),
        status: z
          .enum(['draft', 'stable', 'stale', 'deprecated', 'archived', 'ratified'])
          .default('stable'),
        related: stringList.optional(),
        resource: z.string().trim().min(1).optional(),
      }),
    }),
  }),
};
