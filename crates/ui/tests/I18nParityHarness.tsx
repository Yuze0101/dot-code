import { mount, Text, View } from "nsh";
import en from "../locales/en.json";
import zh from "../locales/zh.json";

function flatten(value: unknown, prefix = ""): Record<string, string> {
  if (value === null || typeof value !== "object") {
    return prefix.length > 0 ? { [prefix]: String(value) } : {};
  }
  const out: Record<string, string> = {};
  for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
    const next = prefix.length > 0 ? `${prefix}.${key}` : key;
    if (item !== null && typeof item === "object") {
      Object.assign(out, flatten(item, next));
    } else {
      out[next] = String(item);
    }
  }
  return out;
}

const enFlat = Object.fromEntries(
  Object.entries(flatten(en)).filter(([key]) => !key.startsWith("_")),
);
const zhFlat = Object.fromEntries(
  Object.entries(flatten(zh)).filter(([key]) => !key.startsWith("_")),
);

const enKeys = Object.keys(enFlat);
const zhKeys = Object.keys(zhFlat);
const enKeySet = new Set(enKeys);
const zhKeySet = new Set(zhKeys);
const enOnly = enKeys.filter((key) => !zhKeySet.has(key));
const zhOnly = zhKeys.filter((key) => !enKeySet.has(key));

function placeholders(text: string): string {
  return Array.from(text.matchAll(/%\{([^{}]+)\}/g))
    .map((match) => match[1])
    .sort()
    .join(",");
}

const placeholderMismatches = enKeys.filter(
  (key) =>
    zhKeySet.has(key) &&
    placeholders(enFlat[key]) !== placeholders(zhFlat[key] ?? ""),
);
const empties = enKeys.filter(
  (key) =>
    enFlat[key].trim().length === 0 ||
    (zhKeySet.has(key) && (zhFlat[key] ?? "").trim().length === 0),
);

const ok =
  enOnly.length === 0 &&
  zhOnly.length === 0 &&
  placeholderMismatches.length === 0 &&
  empties.length === 0;

mount(() => (
  <View>
    <Text testID="parity-status">{ok ? "ok" : "fail"}</Text>
    <Text testID="parity-counts">
      {`en=${enKeys.length} zh=${zhKeys.length} en_only=${enOnly.length} zh_only=${zhOnly.length}`}
    </Text>
    <Text testID="parity-placeholders">
      {`mismatches=${placeholderMismatches.length}`}
    </Text>
    <Text testID="parity-empties">{`empty=${empties.length}`}</Text>
  </View>
));
