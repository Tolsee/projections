// The detail panel's shared look: its sections, headings, one chip size and fact lists, and how it words kinds.

export const heading = 'pj:text-xs pj:font-semibold pj:text-muted-foreground'
export const section = 'pj:flex pj:min-w-0 pj:flex-col pj:gap-2 pj:px-4 pj:py-3 pj:[&+&]:border-t pj:[&+&]:border-divider'
/** Every change chip in the panel, in the item's header and on its connections, is this one size. */
export const chip =
  'ph-change-pill pj:inline-flex pj:h-5 pj:shrink-0 pj:items-center pj:rounded-full pj:border pj:px-1.5 pj:text-xs pj:font-medium pj:whitespace-nowrap'
export const facts = 'pj:grid pj:min-w-0 pj:grid-cols-[max-content_minmax(0,1fr)] pj:gap-x-4 pj:gap-y-1'

/** How an extraction says how sure it is, where it isn't authoritative, in words. */
export const confidenceWords: Record<string, string> = {
  derived: 'Derived from other facts, not declared directly.',
  inferred: 'Inferred by the extractor, so it may be wrong.',
}

/** A kind or an evidence kind as words, as written: `declared-service-catalog` reads "declared service catalog". */
export function words(text: string): string {
  return text.replaceAll(/[-_]+/gu, ' ').trim()
}
