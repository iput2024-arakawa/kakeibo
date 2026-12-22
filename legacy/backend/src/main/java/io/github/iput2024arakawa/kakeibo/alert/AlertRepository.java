package io.github.iput2024arakawa.kakeibo.alert;

import java.util.List;

import org.springframework.data.jpa.repository.JpaRepository;

public interface AlertRepository extends JpaRepository<Alert, String> {

	List<Alert> findByReadAtIsNullOrderByCreatedAtDesc();

	List<Alert> findAllByOrderByCreatedAtDesc();

	List<Alert> findByTransactionId(String transactionId);
}
