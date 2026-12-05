class UnitQrisConfigModel {
  final int unitId;
  final bool qrisConfigured;
  final String? qrisPreview;
  final String? gobizPhoneMasked;
  final String? gobizMerchantId;
  final String? gobizMerchantName;
  final String authStatus; // unconfigured | otp_pending | connected | expired
  final int pollIntervalSecs;
  final String? lastError;
  final String? lastPolledAt;
  final bool mockMode;

  const UnitQrisConfigModel({
    required this.unitId,
    required this.qrisConfigured,
    this.qrisPreview,
    this.gobizPhoneMasked,
    this.gobizMerchantId,
    this.gobizMerchantName,
    required this.authStatus,
    required this.pollIntervalSecs,
    this.lastError,
    this.lastPolledAt,
    required this.mockMode,
  });

  bool get isConnected => authStatus == 'connected' && (gobizMerchantId?.isNotEmpty ?? false);
  bool get isOtpPending => authStatus == 'otp_pending';
  bool get isExpired => authStatus == 'expired';

  factory UnitQrisConfigModel.fromJson(Map<String, dynamic> json) {
    return UnitQrisConfigModel(
      unitId: (json['unit_id'] as num?)?.toInt() ?? 0,
      qrisConfigured: json['qris_configured'] == true,
      qrisPreview: json['qris_preview'] as String?,
      gobizPhoneMasked: json['gobiz_phone_masked'] as String?,
      gobizMerchantId: json['gobiz_merchant_id'] as String?,
      gobizMerchantName: json['gobiz_merchant_name'] as String?,
      authStatus: json['auth_status'] as String? ?? 'unconfigured',
      pollIntervalSecs: (json['poll_interval_secs'] as num?)?.toInt() ?? 6,
      lastError: json['last_error'] as String?,
      lastPolledAt: json['last_polled_at'] as String?,
      mockMode: json['mock_mode'] == true,
    );
  }
}

class QrisPaymentSession {
  final String paymentCode;
  final int unitId;
  final double baseAmount;
  final int uniqueCode;
  final double totalAmount;
  final String qrisPayload;
  final String status; // pending | paid | expired | cancelled | failed
  final bool autoVerifyEnabled;
  final bool mockMode;
  final String? gobizTxId;
  final String? confirmedBy;
  final String expiresAt;
  final int remainingSeconds;
  final String? paidAt;
  final int? trxId;

  const QrisPaymentSession({
    required this.paymentCode,
    required this.unitId,
    required this.baseAmount,
    required this.uniqueCode,
    required this.totalAmount,
    required this.qrisPayload,
    required this.status,
    required this.autoVerifyEnabled,
    required this.mockMode,
    this.gobizTxId,
    this.confirmedBy,
    required this.expiresAt,
    required this.remainingSeconds,
    this.paidAt,
    this.trxId,
  });

  bool get isPending => status == 'pending';
  bool get isPaid => status == 'paid';
  bool get isExpired => status == 'expired';
  bool get isCancelled => status == 'cancelled';
  bool get isFailed => status == 'failed';
  bool get isTerminal => isPaid || isExpired || isCancelled || isFailed;

  factory QrisPaymentSession.fromJson(Map<String, dynamic> json) {
    return QrisPaymentSession(
      paymentCode: json['payment_code'] as String? ?? '',
      unitId: (json['unit_id'] as num?)?.toInt() ?? 0,
      baseAmount: (json['base_amount'] as num?)?.toDouble() ?? 0.0,
      uniqueCode: (json['unique_code'] as num?)?.toInt() ?? 0,
      totalAmount: (json['total_amount'] as num?)?.toDouble() ?? 0.0,
      qrisPayload: json['qris_payload'] as String? ?? '',
      status: json['status'] as String? ?? 'pending',
      autoVerifyEnabled: json['auto_verify_enabled'] == true,
      mockMode: json['mock_mode'] == true,
      gobizTxId: json['gobiz_tx_id'] as String?,
      confirmedBy: json['confirmed_by'] as String?,
      expiresAt: json['expires_at'] as String? ?? '',
      remainingSeconds: (json['remaining_seconds'] as num?)?.toInt() ?? 0,
      paidAt: json['paid_at'] as String?,
      trxId: (json['trx_id'] as num?)?.toInt(),
    );
  }
}
