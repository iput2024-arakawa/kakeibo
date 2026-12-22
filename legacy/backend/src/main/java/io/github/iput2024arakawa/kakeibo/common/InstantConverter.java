package io.github.iput2024arakawa.kakeibo.common;

import java.time.Instant;

import jakarta.persistence.AttributeConverter;
import jakarta.persistence.Converter;

@Converter(autoApply = true)
public class InstantConverter implements AttributeConverter<Instant, String> {

	@Override
	public String convertToDatabaseColumn(Instant value) {
		return value == null ? null : Timestamps.format(value);
	}

	@Override
	public Instant convertToEntityAttribute(String value) {
		return value == null ? null : Instant.parse(value);
	}
}
