package io.github.iput2024arakawa.kakeibo.category;

import java.util.List;

import org.springframework.data.jpa.repository.JpaRepository;

public interface CategoryRepository extends JpaRepository<Category, String> {

	List<Category> findAllByOrderBySortOrderAsc();
}
