import { compute, type DashboardData, type Range, type Sums, type View } from "./data";

function cost(sums: Sums) {
  return {
    costUsd: sums.cost,
    premiumUsd: sums.premium,
    cacheSavingsUsd: sums.savings,
    requests: sums.requests,
    unpricedRequests: sums.unpriced,
  };
}

function tokens(sums: Sums) {
  return {
    totalTokens: sums.tokens,
    tokens: {
      input: sums.input,
      cacheRead: sums.cacheRead,
      cacheWrite: sums.cacheWrite,
      output: sums.output,
      reasoning: sums.reasoning,
    },
    requests: sums.requests,
  };
}

function localDateKey(ms: number) {
  const date = new Date(ms);
  return [date.getFullYear(), date.getMonth() + 1, date.getDate()]
    .map((part, i) => String(part).padStart(i === 0 ? 4 : 2, "0"))
    .join("-");
}

export function buildExport(data: DashboardData, range: Range, provider: string, sections: readonly View[]) {
  const includeCost = sections.includes("cost");
  const includeTokens = sections.includes("tokens");
  const includeLimits = sections.includes("limits");
  const providers = data.providers
    .map(({ id }, index) => ({ id, index }))
    .filter(({ id }) => provider === "all" || provider === id);
  const result = includeCost || includeTokens ? compute(data, range, provider) : null;

  function breakdown<T>(report: NonNullable<typeof result>, usage: (sums: Sums) => T) {
    return {
      total: usage(report.total),
      byProvider: providers
        .filter(({ index }) => report.byProvider[index].requests > 0)
        .map(({ id, index }) => ({ provider: id, usage: usage(report.byProvider[index]) })),
      byModel: report.byModel
        .map((row) => ({ provider: data.providers[row.provider].id, model: row.model, usage: usage(row) }))
        .sort((a, b) => a.provider.localeCompare(b.provider) || a.model.localeCompare(b.model)),
      byTime: report.win.slots.map(({ ms }, index) => ({
        time: report.win.hourly ? new Date(ms).toISOString() : localDateKey(ms),
        usage: usage(report.bySlot[index]),
      })),
    };
  }

  return {
    generatedAt: data.generatedAt,
    providers: providers.map(({ id }) => id),
    range: result ? range : null,
    since: result ? new Date(result.win.slots[0].ms).toISOString() : null,
    interval: result ? (result.win.hourly ? "hour" : "day") : null,
    ...(includeCost && result ? { priceSource: data.priceSource, cost: breakdown(result, cost) } : {}),
    ...(includeTokens && result ? { tokens: breakdown(result, tokens) } : {}),
    ...(includeLimits ? { limits: data.limits.filter((limit) => provider === "all" || limit.provider === provider) } : {}),
  };
}
