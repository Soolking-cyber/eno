'use client'

import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { useMounted } from '@/hooks/use-mounted'
import { useEffect, useState, useSyncExternalStore } from 'react'
import { aiConsentAskFirst, readAiConsent, subscribeAiConsent } from '@/lib/ai-consent'
import { isNativeVoiceClient } from '@/lib/app-review-gates'
import { useConciergeAvailable } from '@/lib/concierge/client'
import { AiFamilySwitchRow } from '@/components/marketplace/ai-family-switch-row'
import { TripAiSetting } from '@/components/marketplace/trip-ai-consent'
import { VisaPhotoCheckAiSetting } from '@/components/marketplace/visa-ai-consent'

/**
 * Settings → Preferences → CLAUDE AI (Google AI until 2026-11-26: Claude by Anthropic answers first since, Google Gemini as
 * its backup) — one switch per feature family, beside Chat translation. App Store gate
 * `app-ai-notice` (Guideline 5.1.2(i)); what each family sends and what "off" leaves working is in src/lib/ai-consent.ts,
 * and why the answers live on the device is in src/lib/chat-translation-consent.ts.
 *
 * Renders NOTHING unless the gate is on AND this is either native app — off, Settings is unchanged on the web and in both
 * apps. The platform is only known on the client, so the section waits for mount (Preferences is a client tab behind
 * sign-in anyway). The trip row comes from trip-ai-consent.tsx, which eno.vn's build replaces with a stub that renders
 * nothing (eno.vn may not mention a trip service).
 */
export function AiFeaturesSetting() {
  const { tr } = useLanguage()
  const { user } = useAuth()
  const mounted = useMounted()
  const guideOpen = useConciergeAvailable()
  const voiceYes = useSyncExternalStore(subscribeAiConsent, () => readAiConsent('voice_guide', user?.id) === 'on', () => false)
  // Once shown, the row stays for this visit and this account (commit review rounds 4 and 6, opus): turning a stored "yes"
  // off must not pull the switch from under the finger, and another account starts afresh.
  const [shownFor, setShownFor] = useState<string | null>(null)
  const voiceNow = mounted && isNativeVoiceClient() && (guideOpen || voiceYes)
  useEffect(() => { if (voiceNow && user?.id) setShownFor(user.id) }, [voiceNow, user?.id])
  if (!mounted || !user || !aiConsentAskFirst()) return null
  // The voice guide's row only in an app built for it (owner, 2026-10-29): while the guide is open to this account (commit
  // review, opus: never a consent for a feature the person cannot use) — OR while a "yes" of theirs is stored, so it can
  // always be taken back (round 3, codex). Its recipients are not Claude and Google alone, so the heading and the sentence
  // under it say "AI". Every earlier binary sees this section exactly as before.
  const voice = voiceNow || (shownFor === user.id && isNativeVoiceClient())
  return (
    <section>
      <h2 className="text-xs font-semibold text-ink-4">{voice ? tr('AI features', 'Tính năng AI') : tr('Claude AI', 'AI Claude')}</h2>
      <p className="mt-1 text-xs text-muted-foreground">
        {voice
          ? tr(
            'These features send what you say or type, or the photo you choose, to AI services. Each one asks you the first time; you can change your answer here.',
            'Các tính năng này gửi lời bạn nói hoặc nhập, hoặc ảnh bạn chọn, đến các dịch vụ AI. Mỗi tính năng sẽ hỏi bạn ở lần đầu; bạn có thể đổi lựa chọn tại đây.',
          )
          : tr(
            'These features send what you type, or the photo you choose, to Anthropic (Claude AI), with Google as backup. Each one asks you the first time; you can change your answer here.',
            'Các tính năng này gửi nội dung bạn nhập, hoặc ảnh bạn chọn, đến Anthropic (AI Claude), dự phòng là Google. Mỗi tính năng sẽ hỏi bạn ở lần đầu; bạn có thể đổi lựa chọn tại đây.',
          )}
      </p>
      <div className="mt-3 space-y-4">
        {voice && (
          <AiFamilySwitchRow
            family="voice_guide"
            label={tr('Voice guide', 'Trợ lý giọng nói')}
            description={tr(
              'While it listens, your voice goes to eno’s own speech server, or to Soniox when ours is busy or unavailable, to be turned into words; what it heard, your last few turns and the page you are on go to OpenAI (Anthropic’s Claude as backup, then Google Gemini) to answer. Off: eno AI’s text chat answers instead.',
              'Khi trợ lý nghe, giọng nói của bạn được gửi đến máy chủ giọng nói của eno, hoặc đến Soniox khi máy chủ của eno bận hoặc không hoạt động, để chuyển thành chữ; những gì trợ lý nghe được, vài lượt gần nhất và trang bạn đang xem được gửi đến OpenAI (dự phòng là Claude của Anthropic, rồi Google Gemini) để trả lời. Khi tắt: eno AI trả lời bằng tin nhắn.',
            )}
          />
        )}
        <AiFamilySwitchRow
          family="assistant"
          label={tr('eno AI assistant', 'Trợ lý eno AI')}
          description={tr(
            'What you type to eno AI, with the last few messages of that chat, goes to Anthropic (Claude, with Google Gemini as backup), and your search words to Google (Vertex AI Search). Off: eno AI answers with a simple keyword search.',
            'Nội dung bạn nhập cho eno AI, cùng vài tin nhắn gần nhất của cuộc trò chuyện đó, được gửi đến Anthropic (Claude, dự phòng là Google Gemini), và từ khóa tìm kiếm được gửi đến Google (Vertex AI Search). Khi tắt: eno AI trả lời bằng tìm kiếm từ khóa đơn giản.',
          )}
        />
        <AiFamilySwitchRow
          family="listing"
          label={tr('AI help when posting', 'Trợ giúp AI khi đăng tin')}
          description={tr(
            '“Autofill from photo” sends your cover photo, and “Polish with AI” your description, to Anthropic (Claude, with Google Gemini as backup). Off: these two buttons are unavailable.',
            '“Tự điền từ ảnh” gửi ảnh bìa, và “Chỉnh bằng AI” gửi phần mô tả của bạn, đến Anthropic (Claude, dự phòng là Google Gemini). Khi tắt: không dùng được hai nút này.',
          )}
        />
        <AiFamilySwitchRow
          family="photo_search"
          label={tr('Search by photo', 'Tìm bằng ảnh')}
          description={tr(
            'The photo you choose is sent to Anthropic (Claude, with Google Gemini as backup) to recognise the item. Off: search by photo is unavailable; typing a search still works.',
            'Ảnh bạn chọn được gửi đến Anthropic (Claude, dự phòng là Google Gemini) để nhận diện món đồ. Khi tắt: không dùng được tìm bằng ảnh; bạn vẫn có thể gõ để tìm.',
          )}
        />
        <AiFamilySwitchRow
          family="teacher_cv"
          label={tr('Reading your CV', 'Đọc CV của bạn')}
          description={tr(
            'The CV you choose in the teacher profile form is sent to Anthropic (Claude, with Google Gemini as backup) to fill in your profile; eno does not keep it. Off: you fill in your profile yourself.',
            'CV bạn chọn trong biểu mẫu hồ sơ giáo viên được gửi đến Anthropic (Claude, dự phòng là Google Gemini) để điền hồ sơ; eno không lưu tệp. Khi tắt: bạn tự điền hồ sơ.',
          )}
        />
        <AiFamilySwitchRow
          family="teacher_bio"
          label={tr('Improving your About text', 'Cải thiện phần giới thiệu')}
          description={tr(
            '“Improve with AI” sends your About text and your answers in the teacher profile form to Anthropic (Claude, with Google Gemini as backup), outside Vietnam, to rewrite the text — never your profile’s name or phone number field, photo, video or CV. Off: you write it yourself.',
            '“Cải thiện bằng AI” gửi phần giới thiệu và các câu trả lời của bạn trong biểu mẫu hồ sơ giáo viên đến Anthropic (Claude, dự phòng là Google Gemini), ngoài Việt Nam, để viết lại đoạn giới thiệu — không bao giờ gồm mục họ tên hay số điện thoại trong hồ sơ, ảnh, video hay CV. Khi tắt: bạn tự viết.',
          )}
        />
        <TripAiSetting />
        <VisaPhotoCheckAiSetting />
      </div>
    </section>
  )
}
