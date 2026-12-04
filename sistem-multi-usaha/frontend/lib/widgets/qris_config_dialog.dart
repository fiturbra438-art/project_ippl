import 'dart:async';
import 'package:flutter/material.dart';
import '../models/qris_models.dart';
import '../services/api_service.dart';
import '../theme/app_theme.dart';

class QrisConfigDialog extends StatefulWidget {
  final int unitId;
  final String unitName;

  const QrisConfigDialog({
    super.key,
    required this.unitId,
    required this.unitName,
  });

  @override
  State<QrisConfigDialog> createState() => _QrisConfigDialogState();
}

class _QrisConfigDialogState extends State<QrisConfigDialog> {
  final _qrisCtrl = TextEditingController();
  final _phoneCtrl = TextEditingController();
  final _otpCtrl = TextEditingController();
  int _pollIntervalSecs = 6;

  UnitQrisConfigModel? _config;
  bool _isLoading = true;
  bool _isSaving = false;
  bool _isRequestingOtp = false;
  bool _isVerifyingOtp = false;
  bool _isDisconnecting = false;
  String? _errorMsg;
  String? _successMsg;
  int _otpCooldown = 0;
  Timer? _cooldownTimer;

  @override
  void initState() {
    super.initState();
    _loadConfig();
  }

  @override
  void dispose() {
    _cooldownTimer?.cancel();
    _qrisCtrl.dispose();
    _phoneCtrl.dispose();
    _otpCtrl.dispose();
    super.dispose();
  }

  void _startCooldown(int seconds) {
    _cooldownTimer?.cancel();
    setState(() => _otpCooldown = seconds);
    _cooldownTimer = Timer.periodic(const Duration(seconds: 1), (t) {
      if (!mounted) {
        t.cancel();
        return;
      }
      if (_otpCooldown <= 1) {
        t.cancel();
        setState(() => _otpCooldown = 0);
      } else {
        setState(() => _otpCooldown--);
      }
    });
  }

  Future<void> _loadConfig() async {
    setState(() {
      _isLoading = true;
      _errorMsg = null;
    });
    final res = await ApiService.get('/usaha/${widget.unitId}/qris-config');
    if (!mounted) return;
    if (res != null && res['status'] == 'success' && res['data'] != null) {
      final cfg = UnitQrisConfigModel.fromJson(
        Map<String, dynamic>.from(res['data'] as Map),
      );
      setState(() {
        _config = cfg;
        _pollIntervalSecs = cfg.pollIntervalSecs.clamp(5, 60);
        _isLoading = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Gagal memuat konfigurasi QRIS.';
        _isLoading = false;
      });
    }
  }

  Future<void> _saveConfig() async {
    final qrisText = _qrisCtrl.text.trim();
    final phoneText = _phoneCtrl.text.trim();

    if (qrisText.isEmpty && phoneText.isEmpty && _config == null) {
      setState(() {
        _errorMsg = 'Isi minimal string QRIS statis atau nomor HP GoBiz.';
      });
      return;
    }

    setState(() {
      _isSaving = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final body = <String, dynamic>{
      'poll_interval_secs': _pollIntervalSecs,
    };
    if (qrisText.isNotEmpty) body['qris_static_string'] = qrisText;
    if (phoneText.isNotEmpty) body['gobiz_phone'] = phoneText;

    final res = await ApiService.put('/usaha/${widget.unitId}/qris-config', body);
    if (!mounted) return;

    if (res != null && res['status'] == 'success' && res['data'] != null) {
      setState(() {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
        _qrisCtrl.clear();
        _phoneCtrl.clear();
        _successMsg = res['message'] as String? ?? 'Konfigurasi QRIS berhasil disimpan.';
        _isSaving = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Gagal menyimpan konfigurasi QRIS.';
        _isSaving = false;
      });
    }
  }

  Future<void> _requestOtp() async {
    // Jika user baru mengetik nomor HP tapi belum klik Simpan, simpan dulu otomatis
    if (_phoneCtrl.text.trim().isNotEmpty || _qrisCtrl.text.trim().isNotEmpty) {
      await _saveConfig();
      if (_errorMsg != null || !mounted) return;
    }

    setState(() {
      _isRequestingOtp = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final res = await ApiService.post(
      '/usaha/${widget.unitId}/qris-config/request-otp',
      {},
      timeout: const Duration(seconds: 25),
    );
    if (!mounted) return;

    if (res != null && res['status'] == 'success') {
      if (res['data'] != null) {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
      }
      _startCooldown(60);
      setState(() {
        _successMsg = res['message'] as String? ?? 'Kode OTP SMS berhasil dikirim.';
        _isRequestingOtp = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Gagal mengirim OTP ke GoBiz.';
        _isRequestingOtp = false;
      });
    }
  }

  Future<void> _verifyOtp() async {
    final otp = _otpCtrl.text.trim();
    if (otp.isEmpty) {
      setState(() => _errorMsg = 'Masukkan kode OTP yang diterima melalui SMS.');
      return;
    }

    setState(() {
      _isVerifyingOtp = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final res = await ApiService.post(
      '/usaha/${widget.unitId}/qris-config/verify-otp',
      {'otp_code': otp},
      timeout: const Duration(seconds: 25),
    );
    if (!mounted) return;

    if (res != null && res['status'] == 'success') {
      if (res['data'] != null) {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
      }
      _otpCtrl.clear();
      setState(() {
        _successMsg = res['message'] as String? ?? 'Akun GoBiz berhasil terhubung!';
        _isVerifyingOtp = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Verifikasi OTP gagal.';
        _isVerifyingOtp = false;
      });
    }
  }

  Future<void> _disconnect() async {
    setState(() {
      _isDisconnecting = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final res = await ApiService.delete('/usaha/${widget.unitId}/qris-config/disconnect');
    if (!mounted) return;

    if (res != null && res['status'] == 'success') {
      if (res['data'] != null) {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
      }
      setState(() {
        _successMsg = res['message'] as String? ?? 'Koneksi GoBiz berhasil diputuskan.';
        _isDisconnecting = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Gagal memutuskan koneksi GoBiz.';
        _isDisconnecting = false;
      });
    }
  }

  Widget _buildStatusBadge(UnitQrisConfigModel cfg) {
    Color bg;
    Color fg;
    IconData icon;
    String label;

    if (cfg.isConnected) {
      bg = AppTheme.lightGreenBg;
      fg = AppTheme.accentGreen;
      icon = Icons.verified_rounded;
      label = 'Terhubung • ${cfg.gobizMerchantName ?? "Merchant"} (${cfg.gobizMerchantId})';
    } else if (cfg.isOtpPending) {
      bg = const Color(0xFFFEF3C7);
      fg = const Color(0xFFB45309);
      icon = Icons.sms_outlined;
      label = 'Menunggu Verifikasi OTP SMS';
    } else if (cfg.isExpired) {
      bg = const Color(0xFFFEE2E2);
      fg = const Color(0xFFDC2626);
      icon = Icons.warning_amber_rounded;
      label = 'Sesi GoBiz Kedaluwarsa — Perlu Login OTP Ulang';
    } else {
      bg = const Color(0xFFF1F5F9);
      fg = AppTheme.textSecondary;
      icon = Icons.link_off_rounded;
      label = 'Akun GoBiz Belum Terhubung';
    }

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(10),
      ),
      child: Row(
        children: [
          Icon(icon, color: fg, size: 18),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              label,
              style: TextStyle(color: fg, fontSize: 12, fontWeight: FontWeight.w700),
            ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
      title: Row(
        children: [
          const Icon(Icons.qr_code_2_rounded, color: AppTheme.primaryBlue),
          const SizedBox(width: 8),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text(
                  'Pengaturan QRIS GoBiz',
                  style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold),
                ),
                Text(
                  widget.unitName,
                  style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                ),
              ],
            ),
          ),
        ],
      ),
      content: SizedBox(
        width: 480,
        child: _isLoading
            ? const Padding(
                padding: EdgeInsets.all(32),
                child: Center(child: CircularProgressIndicator()),
              )
            : SingleChildScrollView(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (_config != null) _buildStatusBadge(_config!),
                    if (_config?.mockMode == true) ...[
                      const SizedBox(height: 8),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.all(8),
                        decoration: BoxDecoration(
                          color: const Color(0xFFEFF6FF),
                          borderRadius: BorderRadius.circular(8),
                          border: Border.all(color: AppTheme.secondaryBlue),
                        ),
                        child: const Text(
                          'Mode Simulasi (GOBIZ_MOCK_MODE=true) aktif. Anda dapat memasukkan kode OTP sembarang untuk pengujian.',
                          style: TextStyle(fontSize: 11, color: AppTheme.primaryBlue),
                        ),
                      ),
                    ],
                    if (_config?.lastError != null && _config!.lastError!.isNotEmpty) ...[
                      const SizedBox(height: 8),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.all(8),
                        decoration: BoxDecoration(
                          color: const Color(0xFFFEF2F2),
                          borderRadius: BorderRadius.circular(8),
                        ),
                        child: Text(
                          'Catatan terakhir GoBiz: ${_config!.lastError}',
                          style: const TextStyle(fontSize: 11, color: Color(0xFFB91C1C)),
                        ),
                      ),
                    ],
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
                    if (_successMsg != null) ...[
                      const SizedBox(height: 10),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.all(10),
                        decoration: BoxDecoration(
                          color: AppTheme.lightGreenBg,
                          borderRadius: BorderRadius.circular(8),
                        ),
                        child: Text(
                          _successMsg!,
                          style: const TextStyle(
                            fontSize: 12,
                            color: AppTheme.accentGreen,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ),
                    ],
                    const SizedBox(height: 16),
                    const Text(
                      '1. String QRIS Statis Cabang',
                      style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold),
                    ),
                    const SizedBox(height: 4),
                    Text(
                      _config?.qrisConfigured == true
                          ? 'Tersimpan: ${_config!.qrisPreview} (kosongkan jika tidak ingin mengubah)'
                          : 'Scan gambar QRIS GoPay Merchant Anda dengan QR scanner, lalu tempel teks hasil scan (diawali 000201...).',
                      style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                    ),
                    const SizedBox(height: 8),
                    TextField(
                      controller: _qrisCtrl,
                      maxLines: 3,
                      style: const TextStyle(fontSize: 12, fontFamily: 'monospace'),
                      decoration: InputDecoration(
                        hintText: '00020101021126...5802ID...6304XXXX',
                        border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                        isDense: true,
                      ),
                    ),
                    const SizedBox(height: 14),
                    const Text(
                      '2. Nomor HP Akun GoBiz (Login OTP SMS)',
                      style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold),
                    ),
                    const SizedBox(height: 4),
                    if (_config?.gobizPhoneMasked != null)
                      Text(
                        'Nomor tersimpan: ${_config!.gobizPhoneMasked}',
                        style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                      ),
                    const SizedBox(height: 8),
                    Row(
                      children: [
                        Expanded(
                          flex: 2,
                          child: TextField(
                            controller: _phoneCtrl,
                            keyboardType: TextInputType.phone,
                            decoration: InputDecoration(
                              labelText: 'Nomor HP GoBiz',
                              hintText: '08123456789',
                              border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                              isDense: true,
                            ),
                          ),
                        ),
                        const SizedBox(width: 10),
                        Expanded(
                          child: DropdownButtonFormField<int>(
                            value: _pollIntervalSecs,
                            decoration: InputDecoration(
                              labelText: 'Poll (dtk)',
                              border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                              isDense: true,
                            ),
                            items: const [
                              DropdownMenuItem(value: 6, child: Text('6 dtk')),
                              DropdownMenuItem(value: 8, child: Text('8 dtk')),
                              DropdownMenuItem(value: 10, child: Text('10 dtk')),
                              DropdownMenuItem(value: 15, child: Text('15 dtk')),
                            ],
                            onChanged: (v) {
                              if (v != null) setState(() => _pollIntervalSecs = v);
                            },
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 10),
                    SizedBox(
                      width: double.infinity,
                      child: OutlinedButton.icon(
                        onPressed: _isSaving ? null : _saveConfig,
                        icon: _isSaving
                            ? const SizedBox(
                                width: 14,
                                height: 14,
                                child: CircularProgressIndicator(strokeWidth: 2),
                              )
                            : const Icon(Icons.save_outlined, size: 16),
                        label: const Text('Simpan QRIS & Nomor HP'),
                      ),
                    ),
                    const Divider(height: 24),
                    const Text(
                      '3. Verifikasi Akun GoBiz (Pemantauan Otomatis)',
                      style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold),
                    ),
                    const SizedBox(height: 4),
                    const Text(
                      'Setiap tagihan QRIS otomatis memakai kode unik (+Rp 1–99) agar mutasi GoBiz terdeteksi akurat.',
                      style: TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                    ),
                    const SizedBox(height: 10),
                    Row(
                      children: [
                        Expanded(
                          child: ElevatedButton.icon(
                            onPressed: (_isRequestingOtp || _otpCooldown > 0) ? null : _requestOtp,
                            icon: _isRequestingOtp
                                ? const SizedBox(
                                    width: 14,
                                    height: 14,
                                    child: CircularProgressIndicator(
                                      strokeWidth: 2,
                                      color: Colors.white,
                                    ),
                                  )
                                : const Icon(Icons.sms_rounded, size: 16),
                            label: Text(
                              _otpCooldown > 0
                                  ? 'Kirim Ulang (${_otpCooldown}s)'
                                  : 'Kirim OTP SMS',
                            ),
                          ),
                        ),
                        if (_config?.isConnected == true) ...[
                          const SizedBox(width: 8),
                          OutlinedButton.icon(
                            onPressed: _isDisconnecting ? null : _disconnect,
                            style: OutlinedButton.styleFrom(
                              foregroundColor: const Color(0xFFDC2626),
                              side: const BorderSide(color: Color(0xFFFCA5A5)),
                            ),
                            icon: const Icon(Icons.link_off_rounded, size: 16),
                            label: const Text('Putuskan'),
                          ),
                        ],
                      ],
                    ),
                    const SizedBox(height: 10),
                    Row(
                      children: [
                        Expanded(
                          child: TextField(
                            controller: _otpCtrl,
                            keyboardType: TextInputType.number,
                            decoration: InputDecoration(
                              labelText: 'Kode OTP SMS GoBiz',
                              hintText: 'Masukkan kode OTP',
                              border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                              isDense: true,
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                        ElevatedButton(
                          onPressed: _isVerifyingOtp ? null : _verifyOtp,
                          style: ElevatedButton.styleFrom(
                            backgroundColor: AppTheme.accentGreen,
                            foregroundColor: Colors.white,
                            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
                          ),
                          child: _isVerifyingOtp
                              ? const SizedBox(
                                  width: 14,
                                  height: 14,
                                  child: CircularProgressIndicator(
                                    strokeWidth: 2,
                                    color: Colors.white,
                                  ),
                                )
                              : const Text('Verifikasi'),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Tutup'),
        ),
      ],
    );
  }
}
