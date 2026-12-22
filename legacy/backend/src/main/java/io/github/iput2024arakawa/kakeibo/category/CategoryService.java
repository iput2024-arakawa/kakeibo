package io.github.iput2024arakawa.kakeibo.category;

import java.util.Comparator;
import java.util.List;

import io.github.iput2024arakawa.kakeibo.common.BadRequestException;
import io.github.iput2024arakawa.kakeibo.common.NotFoundException;
import io.github.iput2024arakawa.kakeibo.matching.ShopNameNormalizer;
import io.github.iput2024arakawa.kakeibo.transaction.TransactionRepository;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
@Transactional
public class CategoryService {

	private final CategoryRepository categories;
	private final ShopCategoryRuleRepository rules;
	private final TransactionRepository transactions;

	public CategoryService(CategoryRepository categories, ShopCategoryRuleRepository rules,
			TransactionRepository transactions) {
		this.categories = categories;
		this.rules = rules;
		this.transactions = transactions;
	}

	public List<Category> list() {
		return categories.findAllByOrderBySortOrderAsc();
	}

	public Category require(String id) {
		return categories.findById(id).orElseThrow(() -> new BadRequestException("カテゴリがありません"));
	}

	public Category setSmallPaymentTarget(String id, boolean target) {
		Category category = categories.findById(id)
				.orElseThrow(() -> new NotFoundException("カテゴリが見つかりません"));
		category.setSmallPaymentTarget(target);
		return category;
	}

	/** 優先度の高いルール、同じなら長い(より具体的な)パターンを先に使う */
	public List<ShopCategoryRule> rules() {
		return rules.findAll().stream()
				.sorted(Comparator.comparingInt(ShopCategoryRule::getPriority).reversed()
						.thenComparing(r -> -r.getPattern().length()))
				.toList();
	}

	/** @return 当てはまるルールが無ければ null(未分類) */
	public String classify(String shopNormalized) {
		return rules().stream()
				.filter(r -> shopNormalized.contains(r.getPattern()))
				.map(ShopCategoryRule::getCategoryId)
				.findFirst()
				.orElse(null);
	}

	/** ルールを追加し、未分類の明細にもさかのぼって適用する */
	public ShopCategoryRule addRule(String pattern, String categoryId, int priority) {
		String normalized = ShopNameNormalizer.normalize(pattern);
		if (normalized.isEmpty()) {
			throw new BadRequestException("店名を入力してください");
		}
		require(categoryId);
		ShopCategoryRule rule = rules.save(new ShopCategoryRule(normalized, categoryId, priority));
		transactions.findByCategoryIdIsNull().forEach(t -> t.categorize(classify(t.getShopNormalized())));
		return rule;
	}

	public void deleteRule(String id) {
		rules.deleteById(id);
	}
}
