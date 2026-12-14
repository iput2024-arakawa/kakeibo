package io.github.iput2024arakawa.kakeibo.category;

import io.github.iput2024arakawa.kakeibo.common.BaseEntity;
import jakarta.persistence.Column;
import jakarta.persistence.Entity;
import jakarta.persistence.Table;

@Entity
@Table(name = "categories")
public class Category extends BaseEntity {

	private String name;

	@Column(name = "is_small_payment_target")
	private boolean smallPaymentTarget;

	private int sortOrder;

	protected Category() {
	}

	public void setSmallPaymentTarget(boolean smallPaymentTarget) {
		this.smallPaymentTarget = smallPaymentTarget;
	}

	public String getName() {
		return name;
	}

	public boolean isSmallPaymentTarget() {
		return smallPaymentTarget;
	}

	public int getSortOrder() {
		return sortOrder;
	}
}
