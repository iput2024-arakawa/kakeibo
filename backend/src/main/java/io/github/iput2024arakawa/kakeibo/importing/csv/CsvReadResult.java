package io.github.iput2024arakawa.kakeibo.importing.csv;

import java.util.List;

import io.github.iput2024arakawa.kakeibo.importing.ParsedUsage;

/** 読めない行はその行だけエラーにする */
public record CsvReadResult(List<Row> rows, List<RowError> errors) {

	public record Row(int line, ParsedUsage usage) {
	}

	public record RowError(int line, String message) {
	}
}
