import 'dart:async';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';
import 'package:qr_flutter/qr_flutter.dart';
import '../models/qris_models.dart';
import '../services/struk_service.dart';
import '../theme/app_theme.dart';

class QrisPaymentDialog extends StatefulWidget {
  final QrisPaymentSession initialSession;
  final String unitName;
  final Future<QrisPaymentSession?> Function(String paymentCode) onPollStatus;
  final Future<bool> Function(String paymentCode) onCancel;
  final Future<QrisPaymentSession?> Function(String paymentCode) onConfirmManual;
  final Future<QrisPaymentSession?> Function(String paymentCode)? onMockPay;
  final void Function(QrisPaymentSession paidSession) onPaymentCompleted;

  const QrisPaymentDialog({
    super.key,
    required this.initialSession,
    required this.unitName,
    required this.onPollStatus,
    required this.onCancel,
    required this.onConfirmManual,
    required this.onPaymentCompleted,
    this.onMockPay,
  });

  @override
  State<QrisPaymentDialog> createState() => _QrisPaymentDialogState();
}

class _QrisPaymentDialogState extends State<QrisPaymentDialog> {
  final _currency = NumberFormat.currency(locale: 'id_ID', symbol: 'Rp ', decimalDigits: 0);
  final _waCtrl = TextEditingController();

  late QrisPaymentSession _session;
  late int _remainingSeconds;
  Timer? _countdownTimer;
  Timer? _pollTimer;
  bool _isPolling = false;
  bool _isBusyAction = false;
  bool _completionNotified = false;
  bool _expiredPollTriggered = false;
  int _consecutiveFailures = 0;
  String? _statusMessage;

  @override
  void initState() {
    super.initState();
    _session = widget.initialSession;
    _remainingSeconds = _session.remainingSeconds.clamp(0, 3600);

    if (_session.isPending) {
      _startTimers();
    } else if (_session.isPaid) {
      _notifyPaidOnce(_session);
    }
  }

  @override
  void dispose() {
    _stopTimers();
    _waCtrl.dispose();
    super.dispose();
  }

  void _stopTimers() {
    _countdownTimer?.cancel();
    _countdownTimer = null;
    _pollTimer?.cancel();
    _pollTimer = null;
  }

  void _startTimers() {
    _countdownTimer = Timer.periodic(const Duration(seconds: 1), (_) {
      if (!mounted) return;
      if (_remainingSeconds > 0) {
        setState(() => _remainingSeconds--);
      } else if (!_expiredPollTriggered) {
        _expiredPollTriggered = true;
        _pollOnce();
      }
    });

    _scheduleNextPoll();
  }

  void _scheduleNextPoll() {
    _pollTimer?.cancel();
    if (!mounted || !_session.isPending) return;
    int delaySecs = 3;
    if (_consecutiveFailures > 0) {
      delaySecs = (3 * (1 << _consecutiveFailures.clamp(0, 3))).clamp(3, 15);
    } else if (_remainingSeconds == 0) {
      delaySecs = 5;
    }
    _pollTimer = Timer(Duration(seconds: delaySecs), () async {
      await _pollOnce();
      if (mounted && _session.isPending) {
        _scheduleNextPoll();
      }
    });
  }

  void _notifyPaidOnce(QrisPaymentSession paid) {
    if (_completionNotified) return;
    _completionNotified = true;
    widget.onPaymentCompleted(paid);
  }

  Future<void> _pollOnce() async {
    if (_isPolling || !_session.isPending || !mounted) return;
    _isPolling = true;
    try {
      final updated = await widget.onPollStatus(_session.paymentCode);
      if (!mounted) return;
      if (updated == null) {
        _consecutiveFailures++;
        return;
      }
      _consecutiveFailures = 0;
      setState(() {
        _session = updated;
        _remainingSeconds = updated.remainingSeconds.clamp(0, 3600);
      });
      if (!updated.isPending) {
        _stopTimers();
        if (updated.isPaid) {
          _notifyPaidOnce(updated);
        }
      }
    } catch (_) {
      _consecutiveFailures++;
    } finally {
      _isPolling = false;
    }
  }

  Future<void> _handleCancel() async {
    if (_isBusyAction) return;
    setState(() {
      _isBusyAction = true;
      _statusMessage = null;
    });
    final ok = await widget.onCancel(_session.paymentCode);
    if (!mounted) return;
    if (ok) {
      _stopTimers();
      Navigator.pop(context, false);
    } else {
      setState(() {
        _isBusyAction = false;
        _statusMessage = 'Gagal membatalkan tagihan QRIS (mungkin pembayaran baru saja masuk).';
      });
      await _pollOnce();
    }
  }

  Future<void> _handleConfirmManual() async {
    if (_isBusyAction) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(14)),
        title: const Text('Konfirmasi Manual QRIS?', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
        content: Text(
          'Pastikan pembayaran sebesar ${_currency.format(_session.totalAmount)} benar-benar sudah masuk di aplikasi GoBiz / GoPay Merchant Anda sebelum melanjutkan.',
          style: const TextStyle(fontSize: 13),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('Batal'),
          ),
          ElevatedButton(
            style: ElevatedButton.styleFrom(backgroundColor: AppTheme.accentGreen),
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('Ya, Sudah Masuk'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;

    setState(() {
      _isBusyAction = true;
      _statusMessage = null;
    });
    final updated = await widget.onConfirmManual(_session.paymentCode);
    if (!mounted) return;
    if (updated != null && updated.isPaid) {
      _stopTimers();
      setState(() {
        _session = updated;
        _isBusyAction = false;
      });
      _notifyPaidOnce(updated);
    } else {
      setState(() {
        _isBusyAction = false;
        _statusMessage = 'Gagal mengonfirmasi pembayaran manual.';
      });
    }
  }

  Future<void> _handleMockPay() async {
    if (_isBusyAction || widget.onMockPay == null) return;
    setState(() {
      _isBusyAction = true;
      _statusMessage = null;
    });
    final updated = await widget.onMockPay!(_session.paymentCode);
    if (!mounted) return;
    if (updated != null && updated.isPaid) {
      _stopTimers();
      setState(() {
        _session = updated;
        _isBusyAction = false;
      });
      _notifyPaidOnce(updated);
    } else {
      setState(() {
        _isBusyAction = false;
        _statusMessage = 'Gagal menjalankan simulasi pembayaran.';
      });
    }
  }

  String _formatCountdown(int totalSeconds) {
    final mins = (totalSeconds ~/ 60).toString().padLeft(2, '0');
    final secs = (totalSeconds % 60).toString().padLeft(2, '0');
    return '$mins:$secs';
  }

  @override
  Widget build(BuildContext context) {
    return PopScope(
      canPop: !_session.isPending,
      child: AlertDialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(18)),
        title: Row(
          children: [
            Icon(
              _session.isPaid ? Icons.check_circle_rounded : Icons.qr_code_scanner_rounded,
              color: _session.isPaid ? AppTheme.accentGreen : AppTheme.primaryBlue,
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    _session.isPaid
                        ? 'Pembayaran QRIS Diterima'
                        : _session.isExpired
                            ? 'Tagihan QRIS Kedaluwarsa'
                            : _session.isCancelled
                                ? 'Tagihan QRIS Dibatalkan'
                                : _session.isFailed
                                    ? 'Pembayaran QRIS Gagal'
                                    : 'Scan QRIS untuk Membayar',
                    style: const TextStyle(fontSize: 16, fontWeight: FontWeight.bold),
                  ),
                  Text(
                    '${widget.unitName} • ${_session.paymentCode}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                  ),
                ],
              ),
            ),
          ],
        ),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 390),
          child: SizedBox(
            width: double.maxFinite,
            child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (_session.isPaid) ...[
                  Container(
                    width: double.infinity,
                    padding: const EdgeInsets.all(20),
                    decoration: BoxDecoration(
                      color: AppTheme.lightGreenBg,
                      borderRadius: BorderRadius.circular(14),
                      border: Border.all(color: AppTheme.accentGreen.withValues(alpha: 0.4)),
                    ),
                    child: Column(
                      children: [
                        const Icon(Icons.verified_rounded, size: 54, color: AppTheme.accentGreen),
                        const SizedBox(height: 10),
                        const Text(
                          'Pembayaran Lunas & Tercatat!',
                          style: TextStyle(
                            fontSize: 16,
                            fontWeight: FontWeight.bold,
                            color: AppTheme.accentGreen,
                          ),
                        ),
                        const SizedBox(height: 6),
                        Text(
                          _currency.format(_session.totalAmount),
                          style: const TextStyle(
                            fontSize: 22,
                            fontWeight: FontWeight.w900,
                            color: AppTheme.textPrimary,
                          ),
                        ),
                        const SizedBox(height: 8),
                        if (_session.trxId != null)
                          Text(
                            'No. Transaksi POS: #${_session.trxId}',
                            style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600),
                          ),
                        if (_session.gobizTxId != null)
                          Text(
                            'Ref GoBiz: ${_session.gobizTxId}',
                            style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                          ),
                        if (_session.confirmedBy == 'manual_override')
                          const Padding(
                            padding: EdgeInsets.only(top: 4),
                            child: Text(
                              'Dikonfirmasi manual oleh kasir',
                              style: TextStyle(fontSize: 11, color: Color(0xFFB45309)),
                            ),
                          ),
                        const SizedBox(height: 12),
                        TextField(
                          controller: _waCtrl,
                          keyboardType: TextInputType.phone,
                          decoration: InputDecoration(
                            labelText: 'No. WhatsApp Pelanggan (Opsional)',
                            hintText: '08123456789',
                            filled: true,
                            fillColor: Colors.white,
                            prefixIcon: const Icon(Icons.phone_outlined, size: 18),
                            border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                            isDense: true,
                          ),
                        ),
                        const SizedBox(height: 8),
                        SizedBox(
                          width: double.infinity,
                          child: OutlinedButton.icon(
                            onPressed: () async {
                              final rawWa = _waCtrl.text.trim();
                              if (rawWa.isNotEmpty && StrukService.normalizeWaPhone(rawWa) == null) {
                                setState(() => _statusMessage = 'Format nomor WhatsApp tidak valid (contoh: 08123456789).');
                                return;
                              }
                              setState(() => _statusMessage = null);
                              final text = StrukService.formatStrukQris(
                                unitNama: widget.unitName,
                                paymentCode: _session.paymentCode,
                                baseAmount: _session.baseAmount,
                                uniqueCode: _session.uniqueCode,
                                totalAmount: _session.totalAmount,
                                trxId: _session.trxId,
                                gobizTxId: _session.gobizTxId,
                              );
                              final ok = await StrukService.launchWhatsAppStruk(
                                rawPhone: rawWa.isEmpty ? null : rawWa,
                                text: text,
                              );
                              if (!ok) {
                                await Clipboard.setData(ClipboardData(text: text));
                                if (mounted) {
                                  setState(() => _statusMessage = 'WhatsApp tidak terbuka otomatis; teks struk disalin ke clipboard.');
                                }
                              }
                            },
                            icon: const Icon(Icons.chat_rounded, size: 16, color: AppTheme.accentGreen),
                            label: const Text('Kirim Struk ke WhatsApp'),
                          ),
                        ),
                      ],
                    ),
                  ),
                ] else if (_session.isExpired || _session.isCancelled || _session.isFailed) ...[
                  Container(
                    width: double.infinity,
                    padding: const EdgeInsets.all(20),
                    decoration: BoxDecoration(
                      color: const Color(0xFFFEF2F2),
                      borderRadius: BorderRadius.circular(14),
                    ),
                    child: Column(
                      children: [
                        Icon(
                          _session.isExpired
                              ? Icons.timer_off_rounded
                              : _session.isCancelled
                                  ? Icons.cancel_outlined
                                  : Icons.error_outline_rounded,
                          size: 48,
                          color: const Color(0xFFDC2626),
                        ),
                        const SizedBox(height: 8),
                        Text(
                          _session.isExpired
                              ? 'Waktu Pembayaran Habis'
                              : _session.isCancelled
                                  ? 'Tagihan QRIS Dibatalkan'
                                  : 'Finalisasi Pembayaran Gagal',
                          style: const TextStyle(
                            fontSize: 15,
                            fontWeight: FontWeight.bold,
                            color: Color(0xFFDC2626),
                          ),
                        ),
                        const SizedBox(height: 4),
                        Text(
                          _session.isExpired
                              ? 'Stok produk tidak berkurang. Silakan tutup dialog ini dan buat QRIS baru jika pelanggan ingin melanjutkan.'
                              : _session.isCancelled
                                  ? 'Sesi tagihan QRIS telah dibatalkan. Silakan tutup dialog ini dan buat tagihan baru bila diperlukan.'
                                  : 'Pembayaran tidak dapat diselesaikan secara otomatis. Silakan periksa status transaksi atau buat tagihan baru.',
                          textAlign: TextAlign.center,
                          style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                        ),
                      ],
                    ),
                  ),
                ] else ...[
                  // QRIS Dinamis (ukuran responsif agar tidak overflow di HP 360px)
                  LayoutBuilder(
                    builder: (context, constraints) {
                      final qrSize = (constraints.maxWidth - 36).clamp(160.0, 220.0);
                      return Container(
                        padding: const EdgeInsets.all(14),
                        decoration: BoxDecoration(
                          color: Colors.white,
                          borderRadius: BorderRadius.circular(14),
                          border: Border.all(color: AppTheme.cardBorder, width: 1.5),
                          boxShadow: [
                            BoxShadow(
                              color: Colors.black.withValues(alpha: 0.04),
                              blurRadius: 10,
                              offset: const Offset(0, 4),
                            ),
                          ],
                        ),
                        child: QrImageView(
                          data: _session.qrisPayload,
                          version: QrVersions.auto,
                          size: qrSize,
                          backgroundColor: Colors.white,
                          errorCorrectionLevel: QrErrorCorrectLevel.M,
                        ),
                      );
                    },
                  ),
                  const SizedBox(height: 12),
                  // Countdown & Status Polling
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                    decoration: BoxDecoration(
                      color: _session.autoVerifyEnabled
                          ? const Color(0xFFEFF6FF)
                          : const Color(0xFFFEF3C7),
                      borderRadius: BorderRadius.circular(10),
                    ),
                    child: Row(
                      mainAxisAlignment: MainAxisAlignment.center,
                      children: [
                        SizedBox(
                          width: 14,
                          height: 14,
                          child: CircularProgressIndicator(
                            strokeWidth: 2,
                            color: _session.autoVerifyEnabled
                                ? AppTheme.primaryBlue
                                : const Color(0xFFB45309),
                          ),
                        ),
                        const SizedBox(width: 8),
                        Flexible(
                          child: Text(
                            _session.autoVerifyEnabled
                                ? 'Menunggu mutasi GoBiz • ${_formatCountdown(_remainingSeconds)}'
                                : 'Mode QRIS Manual • ${_formatCountdown(_remainingSeconds)}',
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 12,
                              fontWeight: FontWeight.w700,
                              color: _session.autoVerifyEnabled
                                  ? AppTheme.primaryBlue
                                  : const Color(0xFFB45309),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (!_session.autoVerifyEnabled) ...[
                    const SizedBox(height: 8),
                    const Text(
                      'Akun GoBiz unit ini belum terhubung/kedaluwarsa. Setelah pelanggan membayar, cek notifikasi GoBiz lalu klik "Konfirmasi Manual".',
                      textAlign: TextAlign.center,
                      style: TextStyle(fontSize: 11, color: Color(0xFFB45309)),
                    ),
                  ],
                ],
                const SizedBox(height: 14),
                // Rincian Nominal + Kode Unik
                Container(
                  width: double.infinity,
                  padding: const EdgeInsets.all(12),
                  decoration: BoxDecoration(
                    color: const Color(0xFFF8FAFC),
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: AppTheme.cardBorder),
                  ),
                  child: Column(
                    children: [
                      if (_session.uniqueCode > 0) ...[
                        Row(
                          mainAxisAlignment: MainAxisAlignment.spaceBetween,
                          children: [
                            const Flexible(
                              child: Text('Total Belanja', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                            ),
                            const SizedBox(width: 8),
                            Text(_currency.format(_session.baseAmount), style: const TextStyle(fontSize: 12)),
                          ],
                        ),
                        const SizedBox(height: 4),
                        Row(
                          mainAxisAlignment: MainAxisAlignment.spaceBetween,
                          children: [
                            const Flexible(
                              child: Text('Kode Unik QRIS', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                            ),
                            const SizedBox(width: 8),
                            Text(
                              '+Rp ${_session.uniqueCode}',
                              style: const TextStyle(
                                fontSize: 12,
                                fontWeight: FontWeight.bold,
                                color: AppTheme.primaryBlue,
                              ),
                            ),
                          ],
                        ),
                        const Divider(height: 14),
                      ],
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          Expanded(
                            child: Text(
                              _session.uniqueCode > 0 ? 'Total Bayar QRIS' : 'Nominal Tagihan QRIS',
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(fontSize: 13, fontWeight: FontWeight.bold),
                            ),
                          ),
                          const SizedBox(width: 8),
                          Text(
                            _currency.format(_session.totalAmount),
                            style: const TextStyle(
                              fontSize: 17,
                              fontWeight: FontWeight.w900,
                              color: AppTheme.primaryBlue,
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
                if (_statusMessage != null) ...[
                  const SizedBox(height: 10),
                  Text(
                    _statusMessage!,
                    textAlign: TextAlign.center,
                    style: const TextStyle(fontSize: 11, color: Color(0xFFDC2626)),
                  ),
                ],
              ],
            ),
          ),
          ),
        ),
        actions: _session.isPaid
            ? [
                ElevatedButton.icon(
                  onPressed: () => Navigator.pop(context, true),
                  icon: const Icon(Icons.done_all_rounded, size: 18),
                  label: const Text('Selesai & Tutup'),
                ),
              ]
            : (_session.isExpired || _session.isCancelled || _session.isFailed)
                ? [
                    ElevatedButton(
                      onPressed: () => Navigator.pop(context, false),
                      child: const Text('Tutup'),
                    ),
                  ]
                : [
                    TextButton(
                      onPressed: _isBusyAction ? null : _handleCancel,
                      style: TextButton.styleFrom(foregroundColor: const Color(0xFFDC2626)),
                      child: const Text('Batalkan'),
                    ),
                    if (_session.mockMode && widget.onMockPay != null)
                      OutlinedButton.icon(
                        onPressed: _isBusyAction ? null : _handleMockPay,
                        icon: const Icon(Icons.bolt_rounded, size: 16),
                        label: const Text('Simulasi Bayar'),
                      ),
                    OutlinedButton.icon(
                      onPressed: _isBusyAction ? null : _handleConfirmManual,
                      icon: const Icon(Icons.verified_user_outlined, size: 16),
                      label: const Text('Konfirmasi Manual'),
                    ),
                  ],
      ),
    );
  }
}
