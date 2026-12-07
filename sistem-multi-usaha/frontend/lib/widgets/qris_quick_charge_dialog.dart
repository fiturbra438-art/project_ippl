import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/qris_models.dart';
import '../providers/pos_provider.dart';
import '../theme/app_theme.dart';
import 'qris_payment_dialog.dart';

typedef CustomQrisCreator = Future<QrisPaymentSession?> Function({
  required int unitId,
  required double nominal,
  String? keterangan,
  String? customerName,
  bool useUniqueCode,
});

/// Dialog "Tagih via QRIS" dengan nominal bebas, mirip fitur Tagih via QRIS di GoPay Merchant.
class QrisQuickChargeDialog extends StatefulWidget {
  final int unitId;
  final String unitName;
  final CustomQrisCreator? onCreatePayment;
  final VoidCallback? onPaymentSuccess;

  const QrisQuickChargeDialog({
    super.key,
    required this.unitId,
    required this.unitName,
    this.onCreatePayment,
    this.onPaymentSuccess,
  });

  @override
  State<QrisQuickChargeDialog> createState() => _QrisQuickChargeDialogState();
}

class _QrisQuickChargeDialogState extends State<QrisQuickChargeDialog> {
  final _nominalCtrl = TextEditingController();
  final _keteranganCtrl = TextEditingController();
  final _customerCtrl = TextEditingController();
  final _currency = NumberFormat.currency(
    locale: 'id_ID',
    symbol: 'Rp ',
    decimalDigits: 0,
  );

  bool _exactAmount = true; // default nominal persis (unique_code = 0)
  bool _isSubmitting = false;
  String? _errorMsg;

  static const _presetAmounts = [10000, 25000, 50000, 100000, 250000];

  @override
  void dispose() {
    _nominalCtrl.dispose();
    _keteranganCtrl.dispose();
    _customerCtrl.dispose();
    super.dispose();
  }

  int _parseNominal() {
    final digits = _nominalCtrl.text.replaceAll(RegExp(r'[^0-9]'), '');
    return int.tryParse(digits) ?? 0;
  }

  void _applyPreset(int amount) {
    setState(() {
      _nominalCtrl.text = amount.toString();
      _errorMsg = null;
    });
  }

  Future<void> _submit() async {
    final nominal = _parseNominal();
    if (nominal <= 0) {
      setState(() => _errorMsg = 'Masukkan nominal tagihan minimal Rp 1.');
      return;
    }

    setState(() {
      _isSubmitting = true;
      _errorMsg = null;
    });

    final pos = context.read<PosProvider>();
    final creator = widget.onCreatePayment ?? pos.createCustomQrisPayment;
    final session = await creator(
      unitId: widget.unitId,
      nominal: nominal.toDouble(),
      keterangan: _keteranganCtrl.text.trim().isEmpty
          ? 'Tagihan QRIS'
          : _keteranganCtrl.text.trim(),
      customerName: _customerCtrl.text.trim().isEmpty
          ? null
          : _customerCtrl.text.trim(),
      useUniqueCode: !_exactAmount,
    );

    if (!mounted) return;
    if (session == null) {
      setState(() {
        _isSubmitting = false;
        _errorMsg = pos.lastError ?? 'Gagal membuat tagihan QRIS.';
      });
      return;
    }

    final navigator = Navigator.of(context);
    final messenger = ScaffoldMessenger.of(context);
    navigator.pop();

    int? paidTrxId;
    await showDialog<bool>(
      context: navigator.context,
      barrierDismissible: false,
      builder: (_) => QrisPaymentDialog(
        initialSession: session,
        unitName: widget.unitName,
        onPollStatus: pos.fetchQrisPaymentStatus,
        onCancel: pos.cancelQrisPayment,
        onConfirmManual: pos.confirmQrisManual,
        onMockPay: session.mockMode ? pos.triggerMockQrisPay : null,
        onPaymentCompleted: (paid) {
          paidTrxId = paid.trxId;
          pos.initShiftStatus(widget.unitId);
          widget.onPaymentSuccess?.call();
        },
      ),
    );

    if (paidTrxId != null) {
      messenger.showSnackBar(
        SnackBar(
          backgroundColor: AppTheme.accentGreen,
          content: Text(
            'Tagihan QRIS lunas! Transaksi #$paidTrxId tercatat otomatis.',
          ),
        ),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final parsed = _parseNominal();

    return AlertDialog(
      insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(18)),
      title: Row(
        children: [
          Container(
            padding: const EdgeInsets.all(8),
            decoration: BoxDecoration(
              color: AppTheme.lightGreenBg,
              borderRadius: BorderRadius.circular(10),
            ),
            child: const Icon(
              Icons.qr_code_2_rounded,
              color: AppTheme.accentGreen,
            ),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text(
                  'Tagih via QRIS',
                  style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold),
                ),
                Text(
                  widget.unitName,
                  style: const TextStyle(
                    fontSize: 12,
                    color: AppTheme.textSecondary,
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
      content: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: SizedBox(
          width: double.maxFinite,
          child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'Tentukan nominal tagihan. QRIS dinamis akan langsung mengunci nominal saat pembeli scan.',
                style: TextStyle(fontSize: 12, color: AppTheme.textSecondary),
              ),
              const SizedBox(height: 14),
              TextField(
                controller: _nominalCtrl,
                autofocus: true,
                keyboardType: TextInputType.number,
                inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                style: const TextStyle(
                  fontSize: 22,
                  fontWeight: FontWeight.w800,
                  color: AppTheme.primaryBlue,
                ),
                decoration: InputDecoration(
                  labelText: 'Nominal Tagihan (Rp) *',
                  prefixText: 'Rp ',
                  hintText: '50000',
                  border: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(12),
                  ),
                ),
                onChanged: (_) => setState(() => _errorMsg = null),
              ),
              if (parsed > 0) ...[
                const SizedBox(height: 6),
                Text(
                  'Terbaca: ${_currency.format(parsed)}',
                  style: const TextStyle(
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                    color: AppTheme.accentGreen,
                  ),
                ),
              ],
              const SizedBox(height: 10),
              Wrap(
                spacing: 6,
                runSpacing: 6,
                children: _presetAmounts.map((amount) {
                  return ActionChip(
                    label: Text(
                      _currency.format(amount),
                      style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w600),
                    ),
                    onPressed: _isSubmitting ? null : () => _applyPreset(amount),
                  );
                }).toList(),
              ),
              const SizedBox(height: 14),
              TextField(
                controller: _keteranganCtrl,
                decoration: InputDecoration(
                  labelText: 'Catatan / Keterangan (Opsional)',
                  hintText: 'Misal: Pembayaran pesanan meja 3',
                  border: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(10),
                  ),
                  isDense: true,
                ),
              ),
              const SizedBox(height: 10),
              TextField(
                controller: _customerCtrl,
                decoration: InputDecoration(
                  labelText: 'Nama Pelanggan (Opsional)',
                  hintText: 'Misal: Budi',
                  border: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(10),
                  ),
                  isDense: true,
                ),
              ),
              const SizedBox(height: 10),
              Material(
                color: const Color(0xFFF8FAFC),
                shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(10),
                  side: const BorderSide(color: AppTheme.cardBorder),
                ),
                clipBehavior: Clip.antiAlias,
                child: SwitchListTile(
                  dense: true,
                  contentPadding: const EdgeInsets.symmetric(horizontal: 12),
                  title: const Text(
                    'Nominal Persis (Tanpa Kode Unik)',
                    style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold),
                  ),
                  subtitle: Text(
                    _exactAmount
                        ? 'Nominal QRIS persis sesuai input (seperti Tagih via QRIS GoPay Merchant).'
                        : 'Tambahkan kode unik +Rp 1–99 agar beberapa tagihan nominal sama bisa aktif bersamaan.',
                    style: const TextStyle(fontSize: 11),
                  ),
                  value: _exactAmount,
                  activeThumbColor: AppTheme.accentGreen,
                  onChanged: _isSubmitting
                      ? null
                      : (v) => setState(() => _exactAmount = v),
                ),
              ),
              if (_errorMsg != null) ...[
                const SizedBox(height: 10),
                Container(
                  width: double.infinity,
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(
                    color: const Color(0xFFFEE2E2),
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Text(
                    _errorMsg!,
                    style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626)),
                  ),
                ),
              ],
            ],
          ),
        ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: _isSubmitting ? null : () => Navigator.pop(context),
          child: const Text('Batal'),
        ),
        ElevatedButton.icon(
          onPressed: _isSubmitting ? null : _submit,
          style: ElevatedButton.styleFrom(
            backgroundColor: AppTheme.accentGreen,
            foregroundColor: Colors.white,
          ),
          icon: _isSubmitting
              ? const SizedBox(
                  width: 14,
                  height: 14,
                  child: CircularProgressIndicator(
                    strokeWidth: 2,
                    color: Colors.white,
                  ),
                )
              : const Icon(Icons.qr_code_rounded, size: 18),
          label: Text(_isSubmitting ? 'Membuat...' : 'Buat QRIS Tagihan'),
        ),
      ],
    );
  }
}
