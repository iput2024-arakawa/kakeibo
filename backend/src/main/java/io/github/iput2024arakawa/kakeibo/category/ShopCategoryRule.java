package io.github.iput2024arakawa.kakeibo.category;

import io.github.iput2024arakawa.kakeibo.common.BaseEntity;
import jakarta.persistence.Entity;
import jakarta.persistence.Table;

@Entity
@Table(name = "shop_category_rules")
public class ShopCategoryRule extends BaseEntity {

	private String pattern;
	private String categoryId;
	private int priority;

	protected ShopCategoryRule() {
	}

	ShopCategoryRule(String pattern, String categoryId, int priority) {
		this.pattern = pattern;
		this.categoryId = categoryId;
		this.priority = priority;
	}

	public String getPattern() {
		return pattern;
	}

	public String getCategoryId() {
		return categoryId;
	}

	public int getPriority() {
		return priority;
	}
}
