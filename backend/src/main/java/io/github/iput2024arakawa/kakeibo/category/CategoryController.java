package io.github.iput2024arakawa.kakeibo.category;

import java.util.List;

import jakarta.validation.Valid;
import jakarta.validation.constraints.NotBlank;

import org.springframework.http.HttpStatus;
import org.springframework.web.bind.annotation.DeleteMapping;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PatchMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;

@RestController
@RequestMapping("/api")
public class CategoryController {

	public record CategoryResponse(String id, String name, boolean smallPaymentTarget) {

		static CategoryResponse of(Category c) {
			return new CategoryResponse(c.getId(), c.getName(), c.isSmallPaymentTarget());
		}
	}

	public record CategoryPatch(boolean smallPaymentTarget) {
	}

	public record RuleRequest(@NotBlank String pattern, @NotBlank String categoryId, int priority) {
	}

	public record RuleResponse(String id, String pattern, String categoryId, int priority) {

		static RuleResponse of(ShopCategoryRule r) {
			return new RuleResponse(r.getId(), r.getPattern(), r.getCategoryId(), r.getPriority());
		}
	}

	private final CategoryService service;

	public CategoryController(CategoryService service) {
		this.service = service;
	}

	@GetMapping("/categories")
	List<CategoryResponse> categories() {
		return service.list().stream().map(CategoryResponse::of).toList();
	}

	@PatchMapping("/categories/{id}")
	CategoryResponse patch(@PathVariable String id, @RequestBody CategoryPatch request) {
		return CategoryResponse.of(service.setSmallPaymentTarget(id, request.smallPaymentTarget()));
	}

	@GetMapping("/category-rules")
	List<RuleResponse> rules() {
		return service.rules().stream().map(RuleResponse::of).toList();
	}

	@PostMapping("/category-rules")
	@ResponseStatus(HttpStatus.CREATED)
	RuleResponse addRule(@Valid @RequestBody RuleRequest request) {
		return RuleResponse.of(service.addRule(request.pattern(), request.categoryId(), request.priority()));
	}

	@DeleteMapping("/category-rules/{id}")
	@ResponseStatus(HttpStatus.NO_CONTENT)
	void deleteRule(@PathVariable String id) {
		service.deleteRule(id);
	}
}
