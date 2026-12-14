package io.github.iput2024arakawa.kakeibo.card;

import java.util.List;

import org.springframework.data.jpa.repository.JpaRepository;

public interface CardRepository extends JpaRepository<Card, String> {

	List<Card> findByIssuer(CardIssuer issuer);

	List<Card> findAllByOrderByCreatedAtAsc();
}
