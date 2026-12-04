import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:frontend_multi_usaha/models/qris_models.dart';
import 'package:frontend_multi_usaha/widgets/qris_payment_dialog.dart';
import 'package:qr_flutter/qr_flutter.dart';

void main() {
  group('QRIS Models', () {
    test('UnitQrisConfigModel parses connected state correctly', () {
      final cfg = UnitQrisConfigModel.fromJson({
        'unit_id': 7,
        'qris_configured': true,
        'qris_preview': '000201010211266100...6304ABCD',
        'gobiz_phone_masked': '+62 812****789',
        'gobiz_merchant_id': 'M-999111',
        'gobiz_merchant_name': 'Kopi Cabang Utama',
        'auth_status': 'connected',
        'poll_interval_secs': 6,
        'mock_mode': false,
      });

      expect(cfg.unitId, 7);
      expect(cfg.qrisConfigured, isTrue);
      expect(cfg.isConnected, isTrue);
      expect(cfg.isOtpPending, isFalse);
      expect(cfg.gobizMerchantName, 'Kopi Cabang Utama');
    });

    test('QrisPaymentSession parses unique code and totals', () {
      final s = QrisPaymentSession.fromJson({
        'payment_code': 'QRIS-20261204-123456',
        'unit_id': 3,
        'base_amount': 25000,
        'unique_code': 42,
        'total_amount': 25042,
        'qris_payload': '00020101021226610014COM.GO-JEK.WWW5405250425802ID6304ABCD',
        'status': 'pending',
        'auto_verify_enabled': true,
        'mock_mode': true,
        'expires_at': '2026-12-04T16:00:00Z',
        'remaining_seconds': 295,
      });

      expect(s.isPending, isTrue);
      expect(s.uniqueCode, 42);
      expect(s.baseAmount, 25000);
      expect(s.totalAmount, 25042);
      expect(s.autoVerifyEnabled, isTrue);
    });
  });

  group('QrisPaymentDialog widget', () {
    testWidgets('renders QR code, unique code breakdown, and transitions to paid via polling',
        (WidgetTester tester) async {
      final pendingSession = QrisPaymentSession(
        paymentCode: 'QRIS-TEST-001',
        unitId: 1,
        baseAmount: 50000,
        uniqueCode: 37,
        totalAmount: 50037,
        qrisPayload: '00020101021226610014COM.GO-JEK.WWW5405500375802ID6304ABCD',
        status: 'pending',
        autoVerifyEnabled: true,
        mockMode: false,
        expiresAt: '2026-12-04T16:05:00Z',
        remainingSeconds: 300,
      );

      final paidSession = QrisPaymentSession(
        paymentCode: 'QRIS-TEST-001',
        unitId: 1,
        baseAmount: 50000,
        uniqueCode: 37,
        totalAmount: 50037,
        qrisPayload: pendingSession.qrisPayload,
        status: 'paid',
        autoVerifyEnabled: true,
        mockMode: false,
        gobizTxId: 'GOBIZ-TX-777',
        confirmedBy: 'gobiz_auto',
        expiresAt: pendingSession.expiresAt,
        remainingSeconds: 290,
        trxId: 88,
      );

      QrisPaymentSession? completedResult;

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: QrisPaymentDialog(
              initialSession: pendingSession,
              unitName: 'Minimart Merdeka',
              onPollStatus: (_) async => paidSession,
              onCancel: (_) async => true,
              onConfirmManual: (_) async => paidSession,
              onPaymentCompleted: (s) => completedResult = s,
            ),
          ),
        ),
      );

      // Pastikan QR code dan rincian kode unik tampil
      expect(find.byType(QrImageView), findsOneWidget);
      expect(find.text('+Rp 37'), findsOneWidget);
      expect(find.textContaining('Menunggu mutasi GoBiz'), findsOneWidget);

      // Maju 3 detik untuk memicu polling otomatis
      await tester.pump(const Duration(seconds: 3));
      await tester.pumpAndSettle();

      expect(completedResult, isNotNull);
      expect(completedResult!.trxId, 88);
      expect(find.text('Pembayaran QRIS Diterima'), findsOneWidget);
      expect(find.text('No. Transaksi POS: #88'), findsOneWidget);
      expect(find.text('Ref GoBiz: GOBIZ-TX-777'), findsOneWidget);
    });
  });
}
