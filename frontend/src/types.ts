export type Status =
  | 'PROVISIONAL'
  | 'CONFIRMED'
  | 'UNMATCHED_PROVISIONAL'
  | 'UNMATCHED_CSV'
  | 'RESOLVED'

export interface Card {
  id: string
  name: string
  issuer: 'RAKUTEN' | 'OTHER'
  closingDay: number
  paymentDay: number
  paymentMonthOffset: number
  last4: string | null
}

export interface Billing {
  month: string
  periodStart: string
  periodEnd: string
  paymentDate: string
  paymentOnWeekend: boolean
  confirmedAmount: number
  provisionalAmount: number
  unmatchedCsvAmount: number
}

export interface Transaction {
  id: string
  cardId: string | null
  usedOn: string
  amount: number
  shopRaw: string
  shopNormalized: string
  categoryId: string | null
  source: 'EMAIL' | 'CSV' | 'MANUAL'
  status: Status
}

export interface Category {
  id: string
  name: string
  smallPaymentTarget: boolean
}

export interface Rule {
  id: string
  pattern: string
  categoryId: string
  priority: number
}

export interface Alert {
  id: string
  transactionId: string | null
  type: 'UNMATCHED_PROVISIONAL' | 'UNMATCHED_CSV' | 'COUNT_MISMATCH' | 'PARSE_FAILED'
  severity: 'HIGH' | 'NORMAL'
  detail: string | null
}

export interface CsvPreview {
  id: string
  cardId: string | null
  fileName: string
  rowCount: number
  periodStart: string | null
  periodEnd: string | null
  errors: { line: number; message: string }[]
}

export interface MatchSummary {
  confirmed: number
  provisionalOnly: number
  csvOnly: number
  countMismatch: number
  alreadyRecorded: number
}
