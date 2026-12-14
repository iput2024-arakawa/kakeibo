package io.github.iput2024arakawa.kakeibo.importing;

import java.time.Instant;
import java.time.LocalDate;

/** メールとCSVの共通の形。usedAt は時刻が分からなければ null。 */
public record ParsedUsage(LocalDate usedOn, Instant usedAt, long amount, String shopRaw) {
}
