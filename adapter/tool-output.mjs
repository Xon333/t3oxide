// Output extraction adapted from t3term, under the MIT license. See NOTICE.
const OUTPUT_KEYS = ['text', 'content', 'stdout', 'output', 'result', 'file'];

// Text, nested file results, and MCP text-content blocks share this extraction.
// Bound recursion and visited nodes before constructing an inspection response.
export function outputText(value, budget = { nodes: 4096, depth: 0 }, structuredFallback = true) {
  if (--budget.nodes < 0 || budget.depth > 32) { budget.truncated = true; return '…'; }
  if (typeof value === 'string') return value;
  if (value == null) return '';
  if (Array.isArray(value)) {
    const parts = []; let bytes = 0;
    for (const child of value) {
      budget.depth++;
      const next = outputText(child, budget, structuredFallback);
      budget.depth--;
      if (next) { parts.push(next); bytes += Buffer.byteLength(next) + 1; }
      if (bytes > 24 * 1024 || budget.nodes < 0) { budget.truncated = true; parts.push('…'); break; }
    }
    return parts.join('\n');
  }
  if (typeof value === 'object') {
    for (const key of OUTPUT_KEYS) {
      const nested = value[key];
      if (typeof nested === 'string') return nested;
      if (nested && typeof nested === 'object') {
        budget.depth++;
        const next = outputText(nested, budget, structuredFallback);
        budget.depth--;
        return next;
      }
    }
    return structuredFallback ? JSON.stringify(value) : '';
  }
  return String(value);
}
