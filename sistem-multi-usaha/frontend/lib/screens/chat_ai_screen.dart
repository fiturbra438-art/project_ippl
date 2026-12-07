import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import '../models/chat_model.dart';
import '../providers/chat_ai_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/responsive_layout.dart';
import '../widgets/app_sidebar.dart';
import '../widgets/app_drawer.dart';
import 'dashboard_screen.dart';
import 'usaha_screen.dart';
import 'transaksi_screen.dart';
import 'laporan_screen.dart';

class ChatAiScreen extends StatefulWidget {
  const ChatAiScreen({super.key});

  @override
  State<ChatAiScreen> createState() => _ChatAiScreenState();
}

class _ChatAiScreenState extends State<ChatAiScreen> {
  final TextEditingController _inputCtrl = TextEditingController();
  final ScrollController _scrollCtrl = ScrollController();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      context.read<ChatAiProvider>().loadConversations();
    });
  }

  @override
  void dispose() {
    _inputCtrl.dispose();
    _scrollCtrl.dispose();
    super.dispose();
  }

  void _kirimPesan() {
    final text = _inputCtrl.text;
    if (text.trim().isEmpty || context.read<ChatAiProvider>().isBusy) return;
    _inputCtrl.clear();
    context
        .read<ChatAiProvider>()
        .sendMessage(text)
        .then((_) => _scrollToBottom());
  }

  void _scrollToBottom() {
    Future.delayed(const Duration(milliseconds: 150), () {
      if (mounted && _scrollCtrl.hasClients) {
        _scrollCtrl.animateTo(
          _scrollCtrl.position.maxScrollExtent,
          duration: const Duration(milliseconds: 300),
          curve: Curves.easeOut,
        );
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);
    final provider = context.watch<ChatAiProvider>();

    return Scaffold(
      appBar: isMobile
          ? AppBar(
              backgroundColor: AppTheme.surfaceWhite,
              elevation: 0,
              title: const Text('Asisten AI Finansial',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                      color: AppTheme.primaryBlue,
                      fontWeight: FontWeight.bold)),
              actions: [
                if (provider.sisaKuotaAi != null)
                  Center(
                    child: Container(
                      margin: const EdgeInsets.only(right: 12),
                      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                      decoration: BoxDecoration(
                        color: AppTheme.lightGreenBg,
                        borderRadius: BorderRadius.circular(8),
                      ),
                      child: Text(
                        'Kuota: ${provider.sisaKuotaAi}',
                        style: const TextStyle(
                          fontSize: 11,
                          fontWeight: FontWeight.bold,
                          color: AppTheme.accentGreen,
                        ),
                      ),
                    ),
                  ),
              ],
            )
          : null,
      drawer: isMobile ? const AppMobileDrawer(activeRoute: 'chat_ai') : null,
      body: Row(
        children: [
          if (!isMobile) const AppSidebar(activeRoute: 'chat_ai'),
          Expanded(
            child: SafeArea(
              child: Padding(
                padding: EdgeInsets.symmetric(
                    horizontal: isMobile ? 12 : 32, vertical: isMobile ? 10 : 20),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (!isMobile) _buildDesktopHeader(),
                    if (!isMobile) const SizedBox(height: 16),
                    _buildConversationBar(provider),
                    const SizedBox(height: 12),
                    Expanded(
                      child: Container(
                        decoration: BoxDecoration(
                          color: AppTheme.surfaceWhite,
                          borderRadius: BorderRadius.circular(16),
                          border: Border.all(color: AppTheme.cardBorder),
                        ),
                        child: Column(
                          children: [
                            Expanded(
                              child: provider.isLoading &&
                                      provider.messages.isEmpty
                                  ? const Center(
                                      child: CircularProgressIndicator())
                                  : ListView.separated(
                                      controller: _scrollCtrl,
                                      padding: const EdgeInsets.all(20),
                                      itemCount: provider.messages.length,
                                      separatorBuilder: (_, __) =>
                                          const SizedBox(height: 16),
                                      itemBuilder: (context, index) {
                                        final msg = provider.messages[index];
                                        return _buildMessageBubble(msg);
                                      },
                                    ),
                            ),
                            if (provider.error != null)
                              Padding(
                                padding:
                                    const EdgeInsets.fromLTRB(20, 0, 20, 8),
                                child: Row(
                                  children: [
                                    Expanded(
                                        child: Text(provider.error!,
                                            style: const TextStyle(
                                                color: Colors.red,
                                                fontSize: 12))),
                                    if (provider.canRetry)
                                      TextButton(
                                        onPressed: provider.retry,
                                        child: const Text('Coba lagi'),
                                      ),
                                  ],
                                ),
                              ),
                            if (provider.isTyping)
                              Padding(
                                padding: const EdgeInsets.symmetric(
                                    horizontal: 20, vertical: 8),
                                child: const Row(
                                  children: [
                                    SizedBox(
                                      width: 14,
                                      height: 14,
                                      child: CircularProgressIndicator(
                                          strokeWidth: 2,
                                          color: AppTheme.primaryBlue),
                                    ),
                                    SizedBox(width: 8),
                                    Expanded(
                                      child: Text(
                                          'AI sedang menganalisis data portofolio...',
                                          style: TextStyle(
                                              fontSize: 12,
                                              color: AppTheme.textMuted)),
                                    ),
                                  ],
                                ),
                              ),
                            const Divider(
                                height: 1, color: AppTheme.cardBorder),
                            _buildInputBar(),
                          ],
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
      bottomNavigationBar: isMobile ? _buildMobileBottomBar(context) : null,
    );
  }

  Widget _buildConversationBar(ChatAiProvider provider) {
    return Row(
      children: [
        Expanded(
          child: DropdownButtonFormField<String?>(
            key: ValueKey('${provider.conversationId}:${provider.isBusy}'),
            initialValue: provider.conversationId,
            isExpanded: true,
            decoration: const InputDecoration(
              labelText: 'Percakapan',
              prefixIcon: Icon(Icons.history_rounded),
              border: OutlineInputBorder(),
              isDense: true,
            ),
            items: [
              const DropdownMenuItem<String?>(
                  value: null, child: Text('Percakapan baru')),
              if (provider.conversationId != null &&
                  !provider.conversations
                      .any((c) => c.id == provider.conversationId))
                DropdownMenuItem<String?>(
                  value: provider.conversationId,
                  child: const Text('Percakapan aktif'),
                ),
              ...provider.conversations
                  .map((conversation) => DropdownMenuItem<String?>(
                        value: conversation.id,
                        child: Text(conversation.title,
                            overflow: TextOverflow.ellipsis),
                      )),
            ],
            onChanged: provider.isBusy
                ? null
                : (id) {
                    if (id == null) {
                      provider.startNewConversation();
                    } else {
                      provider.loadMessages(id);
                    }
                  },
          ),
        ),
        const SizedBox(width: 8),
        IconButton(
          tooltip: 'Percakapan baru',
          onPressed: provider.isBusy ? null : provider.startNewConversation,
          icon: const Icon(Icons.add_comment_outlined),
        ),
        IconButton(
          tooltip: 'Muat ulang',
          onPressed: provider.isBusy ? null : provider.loadConversations,
          icon: const Icon(Icons.refresh_rounded),
        ),
      ],
    );
  }

  Widget _buildDesktopHeader() {
    final sisaKuota = context.watch<ChatAiProvider>().sisaKuotaAi;

    return Row(
      mainAxisAlignment: MainAxisAlignment.spaceBetween,
      children: [
        Expanded(
          child: Row(
            children: [
              Container(
                padding: const EdgeInsets.all(8),
                decoration: BoxDecoration(
                    color: AppTheme.lightBlueBg,
                    borderRadius: BorderRadius.circular(10)),
                child: const Icon(Icons.auto_awesome_rounded,
                    color: AppTheme.primaryBlue, size: 24),
              ),
              const SizedBox(width: 12),
              const Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text('Konsultasi & Insight AI BI',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                            fontSize: 22,
                            fontWeight: FontWeight.w800,
                            color: AppTheme.textPrimary)),
                    Text(
                        'Tanyakan apa saja seputar data keuangan, alokasi BCG, dan performa cabang.',
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style:
                            TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
                  ],
                ),
              ),
            ],
          ),
        ),
        const SizedBox(width: 12),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
          decoration: BoxDecoration(
            color: AppTheme.lightGreenBg,
            borderRadius: BorderRadius.circular(10),
            border: Border.all(color: const Color(0xFFA7F3D0)),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(Icons.bolt_rounded,
                  size: 18, color: AppTheme.accentGreen),
              const SizedBox(width: 6),
              Text(
                'Sisa Kuota AI: ${sisaKuota ?? '-'} Tanya',
                style: const TextStyle(
                    fontWeight: FontWeight.bold,
                    fontSize: 13,
                    color: AppTheme.accentGreen),
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildMessageBubble(ChatMessageModel msg) {
    return Align(
      alignment: msg.isUser ? Alignment.centerRight : Alignment.centerLeft,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 600),
        child: Column(
          crossAxisAlignment:
              msg.isUser ? CrossAxisAlignment.end : CrossAxisAlignment.start,
          children: [
            Container(
              padding: const EdgeInsets.all(16),
              decoration: BoxDecoration(
                color: msg.isUser ? AppTheme.primaryBlue : AppTheme.lightBlueBg,
                borderRadius: BorderRadius.only(
                  topLeft: const Radius.circular(16),
                  topRight: const Radius.circular(16),
                  bottomLeft: Radius.circular(msg.isUser ? 16 : 4),
                  bottomRight: Radius.circular(msg.isUser ? 4 : 16),
                ),
              ),
              child: Text(
                msg.content,
                style: TextStyle(
                  color: msg.isUser ? Colors.white : AppTheme.textPrimary,
                  fontSize: 14,
                  height: 1.45,
                ),
              ),
            ),
            if (msg.suggestions != null && msg.suggestions!.isNotEmpty) ...[
              const SizedBox(height: 10),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                children: msg.suggestions!.map((sug) {
                  return Material(
                    color: AppTheme.surfaceWhite,
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(10),
                      side: const BorderSide(color: AppTheme.cardBorder),
                    ),
                    clipBehavior: Clip.antiAlias,
                    child: InkWell(
                      onTap: () {
                        _inputCtrl.text = sug;
                        _kirimPesan();
                      },
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                        child: Text(
                          sug,
                          softWrap: true,
                          style: const TextStyle(
                              fontSize: 12, color: AppTheme.primaryBlue, fontWeight: FontWeight.w500),
                        ),
                      ),
                    ),
                  );
                }).toList(),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _buildInputBar() {
    return Padding(
      padding: const EdgeInsets.all(12),
      child: Row(
        children: [
          Expanded(
            child: TextField(
              enabled: !context.watch<ChatAiProvider>().isBusy,
              controller: _inputCtrl,
              onSubmitted: (_) => _kirimPesan(),
              decoration: InputDecoration(
                hintText:
                    'Tanyakan sesuatu (contoh: Bagaimana tren laba bulan ini?)...',
                hintStyle:
                    const TextStyle(fontSize: 13, color: AppTheme.textMuted),
                border: InputBorder.none,
                contentPadding: const EdgeInsets.symmetric(horizontal: 16),
              ),
            ),
          ),
          IconButton(
            icon: const Icon(Icons.send_rounded, color: AppTheme.primaryBlue),
            onPressed:
                context.watch<ChatAiProvider>().isBusy ? null : _kirimPesan,
          ),
        ],
      ),
    );
  }

  Widget _buildMobileBottomBar(BuildContext context) {
    return BottomNavigationBar(
      currentIndex: 0,
      onTap: (index) {
        if (index == 0) {
          Navigator.pushReplacement(context,
              MaterialPageRoute(builder: (_) => const DashboardScreen()));
        } else if (index == 1) {
          Navigator.pushReplacement(
              context, MaterialPageRoute(builder: (_) => const UsahaScreen()));
        } else if (index == 2) {
          Navigator.pushReplacement(context,
              MaterialPageRoute(builder: (_) => const TransaksiScreen()));
        } else if (index == 3) {
          Navigator.pushReplacement(context,
              MaterialPageRoute(builder: (_) => const LaporanScreen()));
        }
      },
      selectedItemColor: AppTheme.primaryBlue,
      unselectedItemColor: AppTheme.textSecondary,
      type: BottomNavigationBarType.fixed,
      backgroundColor: AppTheme.surfaceWhite,
      items: const [
        BottomNavigationBarItem(
            icon: Icon(Icons.dashboard_rounded), label: 'Dashboard'),
        BottomNavigationBarItem(
            icon: Icon(Icons.storefront_rounded), label: 'Usaha'),
        BottomNavigationBarItem(
            icon: Icon(Icons.receipt_long_rounded), label: 'Transaksi'),
        BottomNavigationBarItem(
            icon: Icon(Icons.assessment_rounded), label: 'Laporan'),
      ],
    );
  }
}
