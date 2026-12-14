package io.github.iput2024arakawa.kakeibo.card;

import io.github.iput2024arakawa.kakeibo.common.BaseEntity;
import jakarta.persistence.Entity;
import jakarta.persistence.EnumType;
import jakarta.persistence.Enumerated;
import jakarta.persistence.Table;
import jakarta.persistence.Column;

@Entity
@Table(name = "cards")
public class Card extends BaseEntity {

	private String name;

	@Enumerated(EnumType.STRING)
	private CardIssuer issuer;

	private int closingDay;
	private int paymentDay;
	private int paymentMonthOffset;

	@Column(name = "last4")
	private String last4;

	protected Card() {
	}

	public Card(String name, CardIssuer issuer, int closingDay, int paymentDay, int paymentMonthOffset, String last4) {
		update(name, issuer, closingDay, paymentDay, paymentMonthOffset, last4);
	}

	public void update(String name, CardIssuer issuer, int closingDay, int paymentDay, int paymentMonthOffset,
			String last4) {
		this.name = name;
		this.issuer = issuer;
		this.closingDay = closingDay;
		this.paymentDay = paymentDay;
		this.paymentMonthOffset = paymentMonthOffset;
		this.last4 = last4 == null || last4.isBlank() ? null : last4;
	}

	public String getName() {
		return name;
	}

	public CardIssuer getIssuer() {
		return issuer;
	}

	public int getClosingDay() {
		return closingDay;
	}

	public int getPaymentDay() {
		return paymentDay;
	}

	public int getPaymentMonthOffset() {
		return paymentMonthOffset;
	}

	public String getLast4() {
		return last4;
	}
}
